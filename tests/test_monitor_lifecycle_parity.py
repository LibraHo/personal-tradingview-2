"""Replay browser monitor mutations against V1 and V2 using identical SQLite inputs."""
import asyncio
import itertools
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager
from types import SimpleNamespace
from unittest.mock import patch


async def replay(path):
    from app.notifications import Notifications
    from app.scan_service import ScanService

    @contextmanager
    def connect():
        db = sqlite3.connect(path)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()

    service = ScanService(SimpleNamespace(connect_db=connect), None)
    service.init()
    delivery = Notifications(connect)
    delivery.init()
    channels = [('p', True), ('q', False)]
    with connect() as db:
        for ident, enabled in channels:
            channel = dict(id=ident, name=ident, enabled=enabled, all_monitors=False, monitor_ids=[], confirmation='all')
            db.execute("INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,'{}',0)", (ident,json.dumps(channel)))
    snapshots = []

    def save(label, value):
        with connect() as db:
            stored = {}
            for table,fields in [('scan_plans','id,version,payload,updated'),('scan_monitors','id,payload,updated'),
                    ('scan_checkpoints','*'),('scan_deleted_monitors','*'),('monitor_push_routes','*'),
                    ('notification_outbox','channel_id,event_id,message,status'),('scan_job_history','id,payload'),
                    ('scan_job_pending_results','*')]:
                stored[table] = [tuple(r) for r in db.execute(f'SELECT {fields} FROM {table} ORDER BY rowid')]
        snapshots.append((label, value, stored))

    async def action(label, fn, *args, **kwargs):
        try:
            value=fn(*args,**kwargs)
            if asyncio.iscoroutine(value):
                value=await value
        except (ValueError, KeyError) as err:
            value=[type(err).__name__, str(err)]
        save(label,value)
        return value

    serial=itertools.count()
    rule={'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}
    with patch('app.scan_service.uid', side_effect=lambda:f'fixture-{next(serial)}'), patch('time.time', return_value=1700000000.5):
        plan=service.plan({'name':'旧方案','rules':[rule],'periods':['5m'],'scope':{'kind':'symbols','symbols':['US.AAPL']}})
        group=dict(plan_id=plan['id'],request_id='组 / α',push_channel_ids=['q','p','q'])
        created=await action('create group',service.create_monitor,group)
        mid=created['id']
        await action('repeat group',service.create_monitor,{**group,'push_channel_ids':['p','q'],'validity':{'mode':'always'}})
        await action('request reused',service.create_monitor,{**group,'enabled':False})
        await action('create group without receipt',service.create_monitor,{'plan_id':plan['id']})
        for i,kwargs in enumerate(({'plan_id':'missing'}, {'interval_seconds':True},{'interval_seconds':86401},
                    {'event_mode':'bad'},{'validity':{'mode':'until','expires_at':1}},
                    {'push_channel_ids':['ghost']},{'session_windows':{'bad':[]}})):
            await action('invalid group '+str(i),service.create_monitor,{'plan_id':plan['id'],**kwargs})
        stock=dict(request_id='盯盘 / ß',symbol='US.SPY',plan={'name':'价格🥇','rules':[rule],'periods':['5m']},
                   event_mode='each_bar',interval_seconds=240,push_channel_ids=['q','p'],validity={'mode':'once'},
                   schedule={'kind':'daily','times':['09:30']})
        watch=await action('stock',service.create_stock_watch,stock)
        await action('repeat stock',service.create_stock_watch,{**stock,'push_channel_ids':['p','q','p']})
        await action('stock conflict',service.create_stock_watch,{**stock,'symbol':'US.AAPL'})
        await action('invalid stock',service.create_stock_watch,{**stock,'symbol':'us.AAPL'})
        await action('unknown binding',service.create_stock_watch,{**stock,'request_id':'new','push_channel_ids':['gone']})
        with connect() as db:
            db.execute("""UPDATE scan_monitors SET payload=json_patch(payload,?) WHERE id=?""",
                       (json.dumps(dict(targets=[{'symbol':'US.SPY'}],frozen_boards=[],scope_snapshot={},last_schedule_slot=84,
                       schedule_retry_after=100,validity={'mode':'once'},triggered_at=4,triggered_event_id='event')),mid))
        await action('terminal start',service.set_monitor_flags,mid,enabled=True)
        await action('terminal pause',service.set_monitor_flags,mid,enabled=False,force_run=True,next_run=3)
        await action('renew',service.update_monitor,mid,{'enabled':True,'validity':{'mode':'until','expires_at':1800000000}},
                     {'validity','enabled'})
        await action('reject missing plan after changing bindings',service.update_monitor,mid,{'plan_id':'gone','push_channel_ids':[]},
                     {'plan_id','push_channel_ids'})
        await action('replace plan',service.update_monitor,mid,{'plan_id':watch['plan_id'],'follow_watchlists':False},
                     {'plan_id','follow_watchlists'})
        await action('fixed time',service.update_monitor,mid,{'schedule':{'kind':'daily','times':['13:00']},'interval_seconds':60},
                     {'schedule','interval_seconds'})
        await action('invalid schedule after binding',service.update_monitor,mid,{'schedule':{'kind':'bad'},'push_channel_ids':[]},
                     {'schedule','push_channel_ids'})
        for status in ['running','paused','queued','completed']:
            service.put('jobs',dict(id='job-'+status,status=status,phase='work',monitor_id=mid,results=[],failures=[],
                                    controls=[],plan=plan,created=12,done=0,total=3))
        await action('delete group and jobs',service.delete_monitor,mid)
        await action('repeat delete',service.delete_monitor,mid)
        await action('late retry',service.create_monitor,group)
        await action('delete watch',service.delete_monitor,watch['id'])
        await action('late stock retry',service.create_stock_watch,stock)
        await action('missing flag',service.set_monitor_flags,'absent',enabled=True)
        await action('missing delete',service.delete_monitor,'absent')
    return snapshots


class MonitorLifecycleParity(unittest.TestCase):
    def test_monitor_and_watch_transactions_against_reference(self):
        root=Path(__file__).resolve().parents[1]
        reference=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:
            self.skipTest('requires the frozen V1 service')
        def run(source):
            with tempfile.TemporaryDirectory() as work:
                env=dict(os.environ, PYTHONPATH=str(source), PYTHONHASHSEED='1',
                         MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled')
                data=subprocess.check_output([sys.executable, str(Path(__file__).resolve()), str(Path(work)/'db')],
                                             cwd=source,env=env)
                return json.loads(data)
        old, new=run(reference),run(root)
        self.assertEqual(len(old),len(new))
        for expected, actual in zip(old,new):
            with self.subTest(operation=expected[0]):
                self.assertEqual(expected,actual)


if __name__=='__main__':
    print(json.dumps(asyncio.run(replay(sys.argv[1]))))
