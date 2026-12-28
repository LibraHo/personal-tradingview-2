"""End-to-end local workspace, monitor and signal tests. No external sends."""
import json
import sqlite3
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient
from app import main, scan_engine
from app.notifications import Notifications


class LineWatchTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = str(Path(tmp.name) / 'market.db')
        config = patch.object(main, 'DB', self.path)
        config.start()
        self.addCleanup(config.stop)
        main.init_db()
        main.scan_service.init()
        self.notifications = Notifications(main.connect_db)
        self.notifications.init()
        self.client = TestClient(main.app)
        self.addCleanup(self.client.close)
        self.api = '/api/scanner/'
        self.line = dict(id='line-1', price=100)
        self.points = [dict(time=100,price=100),dict(time=400,price=101)]
        self.chart = dict(drawings={'US.AAPL:5m':[self.line]},
                          trends={'US.AAPL:5m':[dict(id='ray',points=self.points)]})
        self.rev = 0
        self.save()

    def save(self):
        res = self.client.put('/api/settings/workspace', json=dict(
            value=dict(markets=dict(US=self.chart)),drawing_revision=self.rev))
        self.assertEqual(res.status_code, 200, res.text)
        self.assertFalse(res.json()['drawings_conflict'])
        self.rev = res.json()['drawing_revision']

    def create(self, trend=False, token='a', status=200, op='cross_above'):
        right = dict(name='TREND',line='main',params=dict(time1=100,price1=100,time2=400,price2=101)) if trend else dict(name='NUMBER',value=100)
        rule = dict(left=dict(name='PRICE',line='close'),op=op,right=right)
        res = self.client.post(self.api+'stock-watches',json=dict(
            symbol='US.AAPL',request_id=token*32, drawing_id='ray' if trend else 'line-1',
            push_channel_ids=[],interval_seconds=30,event_mode='each_bar',
            plan=dict(name='突破',periods=['5m'],rules=[rule],live=False)))
        self.assertEqual(res.status_code,status,res.text)
        return res.json()

    def test_wait_for_second_anchor_and_next_bar(self):
        self.create(True, 'f', 422, op='gt')
        plan = self.create(True)['plan']
        rows = [dict(time=t, close_time=t+100, confirmed=True, open=p, high=p+1,
                     low=p-1, close=p, volume=100)
                for t,p in [(100,100),(200,100),(300,100),(400,101),(500,102)]]
        for n in [3,4,5]:
            last = scan_engine.evaluate({'5m':rows[:n]},plan,'5m',strict=True)[-1]
            self.assertEqual(last['match'],n==5)
            self.assertTrue(last['valid'])
            self.assertEqual(last['checks'][0].get('waiting_for_anchor',False),n<5)

    def test_follow_move_hide_delete_and_stale_job(self):
        old = self.create(True)
        self.assertEqual(old['id'],self.create(True)['id'])
        self.create(True,'c',422)
        uri = self.api+'monitors/'+old['id']
        self.chart['trends']['US.AAPL:5m'][0]['visible']=False
        self.save()
        self.assertTrue(self.client.get(uri).json()['enabled'])
        self.points[1]['price']=102
        self.save()
        changed = self.client.get(uri).json()
        self.assertEqual(changed['plan_version'],2)
        self.assertEqual(changed['plan']['rules'][0]['right']['params']['price2'],102)
        def signal(m):
            tick = dict(time=time.time(), close_time=time.time()+100, valid=True, match=True, confirmed=True)
            main.scan_service.record(m,m['plan'],dict(symbol='US.AAPL',period='5m'),[tick])
            return self.client.get(self.api+'events').json()['items']
        self.assertEqual(signal(old),[])
        self.assertEqual(len(signal(changed)),1)
        self.chart['trends']={}
        self.save()
        self.assertEqual(self.client.get(uri).status_code,404)
        self.assertEqual(len(signal(changed)),1)
        self.create(True,'f',422)

    def test_independent_push_and_remove(self):
        m=self.create()
        uri=self.api+'monitors/'+m['id']
        self.assertEqual(m['push_channel_ids'],[])
        channel=self.notifications.save(dict(name='测试',enabled=True,url='https://chosen.test/notify'))
        for ids in [[channel['id']],[]]:
            result=self.client.put(uri,json=dict(enabled=True,push_channel_ids=ids))
            self.assertEqual(result.status_code,200,result.text)
            self.assertEqual(result.json()['push_channel_ids'],ids)
        self.line['price']=103.4
        self.save()
        self.assertEqual(self.client.get(uri).json()['plan']['rules'][0]['right']['value'],103.4)
        self.assertEqual(self.client.delete(uri).status_code,200)
        self.save()
        self.assertEqual(self.client.get(self.api+'monitors').json()['items'],[])
        with sqlite3.connect(self.path) as db:
            saved=json.loads(db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()[0])
            self.assertEqual(saved['markets']['US']['drawings']['US.AAPL:5m'][0]['price'],103.4)


class ProjectionTests(unittest.TestCase):
    def test_preview_and_scanner(self):
        import os
        import subprocess
        jobs = []
        params = dict(time1=100, price1=100, time2=400, price2=101)
        for gap in [300, 5700, 63300, 236100]:
            for previous, latest in [(100.5,102.5),(101.5,102.5),(100,102),(101,101.5)]:
                bars = [dict(time=t,close_time=t+300,confirmed=True,close=p,open=p,
                             high=p+1,low=p-1,volume=100)
                        for t,p in [(100,100),(400,previous),(400+gap,latest)]]
                for direction in ['above','below']:
                    jobs.append(dict(bars=bars,params=params,signal=direction))
        if path := os.getenv('LINE_WATCH_LOCAL_BARS'):
            bars = json.loads(Path(path).read_text())
            for end in range(3,len(bars)+1):
                a,b = bars[max(0,end-12)],bars[end-2]
                for signal in ['above','below']:
                    jobs.append(dict(bars=bars[:end],signal=signal,params=dict(
                        time1=a['time'],price1=a['close'],time2=b['time'],price2=b['close'])))
        script = Path(__file__).resolve().parents[1]/'web'/'test-line-watch.mjs'
        output = subprocess.check_output(['node',str(script),'--compare'],
                                         input=json.dumps(jobs).encode())
        for job,preview in zip(jobs,json.loads(output),strict=True):
            plan=scan_engine.validate_plan(preview['plan'])
            point=scan_engine.evaluate({'5m':job['bars']},plan,'5m')[-1]
            self.assertEqual(point['match'],preview['hit'])
            self.assertEqual(point['checks'][0]['right'],preview['price'])
        print(len(jobs),'line price and cross comparisons passed')
