"""Replay OpenD breadth/boards and Eastmoney cohorts against the published V1 sources."""
import asyncio
import importlib
import io
import json
import os
from pathlib import Path
import random
import sys
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import patch
from app import market_analytics, radar


def modules():
    root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires the frozen V1 radar and analytics sources')
    package=ModuleType('_v1_board_reference')
    package.__path__=[str(Path(root)/'app')]
    sys.modules[package.__name__]=package
    return tuple(importlib.import_module(package.__name__+'.'+name) for name in ('radar','market_analytics'))


def outcome(fn,*args):
    try:
        return 'ok',fn(*args)
    except Exception as exc:
        return type(exc).__name__,str(exc)


class RadarParity(unittest.TestCase):
    def test_exchange_breadth(self):
        prior,_=modules()
        def compare(data):
            expected=outcome(prior.distribution_summary,data)
            self.assertEqual(outcome(radar.distribution_summary,data),expected)
        rows=[]
        for kind in ['RISE_LIMIT','FALL_LIMIT','NORMAL_RANGE','POSITIVE_INFINITY','NEGATIVE_INFINITY',None,'其他']:
            for low,high in [(None,None),(0,0),(-0.,-0.),(-2,0),(0,4),(-1,1),(3,-1),('1e-7','12345678'),(True,False)]:
                for count in [None,'4.99',-1,0,2,True,1e200,'inf','NaN']:
                    row=dict(type=kind,left_border=low,right_border=high,stock_count=count)
                    compare({'range_list':[row]})
                    rows.append(row)
        for scope in ['US',None,0,{'name':'沪深'}]:
            compare({'plate':scope,'range_list':rows})
        for bad in [{},{'range_list':None},{'range_list':[{'stock_count':10**400}]}]:
            compare(bad)

    def test_board_pages_and_identifiers(self):
        prior,_=modules()
        codes=['SH.BK1','SH.BK1','US.LIST20077','SZ.LIST0123456789','US.AAPL','US.BRK.B',
               'SH.600000','SZ.000001','US.BK1','US.LIST9999999999','SZ.BK',
               'HK.BK1','SH.BK01234567890','SH.１２３４５６','US.','us.BK3',None,77,'US.A'*6]
        sdk=SimpleNamespace(Plate=SimpleNamespace(INDUSTRY=1,CONCEPT=2,OTHER=3),
            HeatMapPlateType=SimpleNamespace(INDUSTRY=5,CONCEPT=6,THEME=7),Market=SimpleNamespace(US='US',SH='SH'))
        def scrape(mod):
            rows=[{'code':v,'plate':v,'plate_name':None if i%2 else str(i),'stock_name':f'股{i}',
                   'rise_count':'1.5','fall_count':float('inf'),'turnover':'n/a','equal_count':None,
                   'change_rate':0,'leader_stock':0} for i,v in enumerate(codes)]
            frame=SimpleNamespace(to_dict=lambda _:rows)
            service=mod.Radar(None,None)
            service.cached=lambda key,_ttl,f:(key,f())
            calls=[]
            def call(method,**kwargs):
                calls.append((method,kwargs))
                return (frame,'cursor/二',213) if method=='get_heat_map_data' else (frame,)
            service.call=call
            out=[]
            for market in ['US','CN','HK']:
                for kind in ['industry','concept','theme','etf','other']:
                    out.extend([outcome(service.catalog,market,kind),outcome(service.heatmap,market,kind,'p')])
            out.extend(outcome(service.members,c) for c in codes)
            return out,calls
        with patch.dict(sys.modules,{'moomoo':sdk}):
            expected=scrape(prior)
            self.assertEqual(scrape(radar),expected)

    def test_daily_limit_cohorts(self):
        _,prior=modules()
        rng=random.Random(5671)
        codes=[f'SH.{i:06}' for i in range(24)]
        def rows(n,streaks):
            return [dict(symbol=rng.choice(codes),streak=rng.choice(streaks),name=f'行{i}') for i in range(n)]
        for index in range(120):
            streaks=[-2,-1,0,1,2,3,5,8]
            if index%3==1:
                streaks.extend([None,1,2])
            if index%3==2:
                streaks.extend([True,1.,'1',2**68])
            args=(rows(index%39,streaks),rows(index%33,streaks),rows(index%29,streaks))
            expected=outcome(prior.ladder,*args)
            self.assertEqual(outcome(market_analytics.ladder,*args),expected,index)

    def test_analytics_refresh_and_inflight_requests(self):
        _, prior = modules()
        async def replay(mod):
            service = SimpleNamespace(launch=asyncio.create_task)
            analytics = mod.Analytics(service)
            gates = {'CN':asyncio.Event(), 'US':asyncio.Event()}
            fail = set()
            runs = []
            clock_calls = []
            elapsed = 1000
            def clock():
                clock_calls.append(elapsed)
                return elapsed
            def run(market):
                async def produce(state):
                    runs.append(market)
                    state['total'] = 2
                    state['done'] = 1
                    await gates[market].wait()
                    if market in fail:
                        raise RuntimeError('行情暂缺')
                    return {'market':market,'run':len(runs)}
                return produce
            analytics.cn, analytics.us = run('CN'), run('US')
            snapshots = []
            def read(market, refresh=False):
                obj = analytics.get(market,refresh)
                snapshots.append(json.dumps(obj,ensure_ascii=False))
                self.assertIs(obj,analytics.state[market])
                return obj
            with patch.object(mod,'time',SimpleNamespace(time=clock)):
                self.assertEqual(outcome(analytics.get,'HK'), ('ValueError','市场无效'))
                first = read('US')
                self.assertIs(first,read('US',True))
                read('CN')
                await asyncio.sleep(0)
                self.assertIs(first,read('US'))
                gates['US'].set()
                await analytics.tasks['US']
                completed = read('US')['result']
                elapsed += 300
                self.assertIs(completed,read('US')['result'])
                elapsed += .001
                fail.add('US')
                self.assertIs(completed,read('US')['previous'])
                await analytics.tasks['US']
                read('US')
                fail.clear()
                read('US', True)
                await analytics.tasks['US']
                read('US')
                pending = analytics.tasks['CN']
                pending.cancel()
                with self.assertRaises(asyncio.CancelledError):
                    await pending
                self.assertNotIn('CN',analytics.tasks)
                gates['CN'].set()
                read('CN', True)
                await analytics.tasks['CN']
                read('CN')
            return snapshots,runs,clock_calls
        self.assertEqual(asyncio.run(replay(market_analytics)),asyncio.run(replay(prior)))

    def test_us_breadth_daily_history_and_failures(self):
        _,prior=modules()
        symbols=['US.TEST'+str(i) for i in range(14)]
        sizes=[0,1,49,50,51,52,251,252,253,254,377]
        async def replay(mod,n,empty):
            reads=[]
            async def load(code,period):
                reads.append((code,period,state['done'],state['total']))
                index=int(code[7:]) if code.startswith('US.TEST') else sum(map(ord,code))%9
                length=sizes[(index+n)%len(sizes)]
                values=[float(i+1) for i in range(length)]
                if index%4==1: values.reverse()
                if index%4==2: values=[3.1]*length
                if index%4==3 and length>1: values[-2]=0
                rows=[dict(time=1704056400+i*86400,close=v,confirmed=True) for i,v in enumerate(values)]
                if index in (11,12) and rows: del rows[-1]['close' if index==11 else 'time']
                for i in reversed(range(0,len(rows),17)):
                    rows.insert(i,dict(confirmed=False))
                if index==13:
                    error=RuntimeError('行情读取失败')
                    error.detail='测试源未授权'
                    raise error
                return rows
            service=SimpleNamespace(watchlists=lambda:dict(groups=[{'symbols':[] if empty else symbols+symbols+['US.BK1','US.TEST.LIST','SH.600000']}]),
                                    main=SimpleNamespace(),load=load)
            state={'done':0}
            data=await mod.Analytics.us(SimpleNamespace(service=service),state)
            return json.dumps(data,ensure_ascii=False),state,reads
        for n in range(len(sizes)):
            for empty in [True,False]:
                expected=asyncio.run(replay(prior,n,empty))
                self.assertEqual(asyncio.run(replay(market_analytics,n,empty)),expected,(n,empty))

    def test_eastmoney_pages_and_coverage(self):
        _,prior=modules()
        def row(i):
            return dict(c=f'{i:06}',m=i%2,n=f'样本 {i}',amount=123.75 if i%3 else 0,
                        fund=i*7,ltsz=234.55 if i%5 else None,p=None if i%7 else 3200,
                        zdp=i*.01,lbc=2,zbc=0,hybk='测试',fbt=91500,lbt=130201)
        def page(total,records,**meta):
            return dict(rc=0,data=dict(tc=total,qdate='20261211',pool=records,**meta))
        full=[row(i) for i in range(100)]
        cases=[
            [page(0,None)], [page(1,[row(0)])], [page(100,full)],
            [page(102,full),page(102,[row(80),{**row(100),'m':8}])],
            [page(301,full),page(301,full)], [page(1,[])], [page(100,None)],
            [dict(rc=1,data={})],[dict(rc=0,data=None)],
            [dict(rc=0,data=dict(qdate=20261211))],
            [page(2,'invalid')],[page('101',full),page('101',[row(100)])],
            [dict(rc=0,data=dict(tc=0,qdate=20260601,pool=[]))],
            [page(4,[row(0),{**row(0),'n':'覆盖'},{**row(1),'m':3},row(2)])],
            [page(1,[{**row(2),'amount':'not a number'}])],
            [page(150,full),OSError('offline')],
            [page(10200,[{**row(i),'c':str(i+100*n)} for i in range(100)]) for n in range(101)]
        ]
        def replay(mod,pages,endpoint):
            requests=[];delays=[]
            def respond(req,timeout):
                requests.append((req.full_url,dict(req.header_items()),timeout))
                response=pages[len(requests)-1]
                if isinstance(response,Exception):raise response
                return io.BytesIO(json.dumps(response).encode())
            with patch('urllib.request.urlopen',side_effect=respond),patch('time.sleep',side_effect=delays.append),patch('time.time',return_value=123456):
                result=outcome(mod.pool,endpoint,'2026-12-01')
                return result,requests,delays
        for endpoint in ('getTopicZTPool','getTopicZBPool','getTopicQSPool','getTopicDTPool'):
            for i,pages in enumerate(cases):
                expected=replay(prior,pages,endpoint)
                self.assertEqual(replay(market_analytics,pages,endpoint),expected,(endpoint,i))


class CohortFeedbackParity(unittest.TestCase):
    def test_board_and_statistics_use_their_own_shanghai_cutoffs(self):
        from datetime import datetime
        _, prior = modules()
        days = dict.fromkeys(['2026-12-12', '2026-12-01', '2026-12-11', '2026-12-08',
                              '2026-12-10', '2026-12-09', '2026-12-02', '2026-12-03'])
        def replay(mod, hour, minute, day, calendar):
            service = SimpleNamespace(calendar=SimpleNamespace(days=lambda _: calendar))
            calls = []
            def cached(key, ttl, fetch, lock):
                calls.append((key, ttl))
                return fetch()
            def read(kind, requested):
                calls.append((kind, requested))
                symbols = ['A', 'A', 'B'] if kind == 'up' else ['B', 'C', 'C', 'D']
                return {'rows': [{'symbol': s} for s in symbols]}
            service.radar = SimpleNamespace(cached=cached)
            analytics = mod.Analytics(service)
            analytics.read_pool = read
            with patch.object(mod, 'datetime') as clock:
                clock.now.return_value = datetime(2026, 12, 11, hour, minute)
                return outcome(analytics.limit_board, day), calls
        for hour, minute in [(8, 59), (9, 0), (9, 24), (9, 25), (16, 0)]:
            for day in [None, '', '2026-12-11', '2026-12-10', '2026-12-01']:
                for calendar in [days, {}, ['2026-12-10', '2026-12-10']]:
                    args = hour, minute, day, calendar
                    self.assertEqual(replay(market_analytics, *args), replay(prior, *args), args)

    def test_limit_pool_validation_preserves_provider_fields_and_error_priority(self):
        _, prior = modules()
        day = '2026-12-11'
        cases = [
            {'rows': []}, {'source':'', 'rows':[{}], 'trade_date':day},
            {'rows':[], 'source':'授权行情', 'coverage':0.5},
            {}, {'rows':None}, {'rows':()}, {'rows':{}, 'trade_date':day},
            {'rows':[], 'trade_date':None}, {'trade_date':'2026-12-10'},
            {'rows':None, 'stale':True, 'trade_date':'2026-12-10'},
            {'rows':[], 'stale':1, 'error':'上游未更新'}, {'rows':[], 'stale':1, 'error':{'status':429}},
        ]
        def replay(mod, payload):
            requests = []
            def method(kind, date):
                requests.append((kind, date))
                return payload
            def feature(name):
                requests.append(name)
                return method
            host = SimpleNamespace(pool_feed=SimpleNamespace(feature=feature),pool_source='测试源')
            try:
                value = mod.Analytics.read_pool(host, 'up', day)
            except Exception as exc:
                return type(exc).__name__, exc.args, requests
            return json.dumps(value,ensure_ascii=False), value is payload, value['rows'] is payload['rows'], requests
        for payload in cases:
            with self.subTest(payload=payload):
                self.assertEqual(replay(market_analytics,payload),replay(prior,payload))

    def test_two_day_feedback_keeps_batch_boundaries_and_last_quote(self):
        from datetime import datetime
        _, prior = modules()
        def replay(mod, size, mode, hour):
            dates = ['2026-12-08', '2026-12-09', '2026-12-10', '2026-12-11']
            today = dates[-1] if hour >= 9 else dates[-2]
            calls = []
            def read(kind, day):
                if (kind,mode) in [('strong','missing'), ('previous','missing-prior'), ('up','missing-up')]:
                    raise RuntimeError(kind+' 池缺失')
                stocks = [{'symbol': f'SH.{i % 103}', 'streak': 1+i%3} for i in range(size)]
                result = {'rows': stocks, 'trade_date': day}
                if (kind, mode) in [('previous','stale-prior'), ('broken','stale-broken')]:
                    result['stale'] = True
                return result
            def snapshots(symbols):
                calls.append(tuple(symbols))
                if mode=='error' and len(calls)==2:
                    raise OSError('上游临时错误')
                rows=[]
                for code in reversed(symbols):
                    index=int(code.split('.')[1])
                    if index % 11 == 0:
                        continue
                    change=[1e16, 0.1, -1e16, -0.0, 0, 1, 23.25, None][index%8]
                    rows.append(dict(symbol=code,change_percent=change,update_time=today+' 15:00'))
                    if index%13==0:
                        rows.append(dict(symbol=code,change_percent=2,update_time='2000-01-01'))
                return rows, mode=='stale' and len(calls)%2==1
            service=SimpleNamespace(calendar=SimpleNamespace(days=lambda _:dates),
                                    radar=SimpleNamespace(cached=lambda key,ttl,fetch:fetch()))
            analytics=mod.Analytics(service)
            analytics.read_pool=read
            analytics.snapshot_feed=SimpleNamespace(snapshots=snapshots,provider=SimpleNamespace(source_id='测试'))
            state={'done':0}
            with patch.object(mod,'datetime') as clock:
                clock.now.return_value=datetime(2026,12,11,hour,0)
                result=asyncio.run(analytics.cn(state))
            # Serializing also detects integer/float changes and ordering differences.
            return json.dumps(result,ensure_ascii=False), calls, state
        for size in [0, 1, 99, 100, 101, 211]:
            for mode in ['normal', 'stale', 'error', 'missing','missing-prior','missing-up','stale-prior','stale-broken']:
                for hour in [8, 9]:
                    args = size, mode, hour
                    self.assertEqual(replay(market_analytics,*args),replay(prior,*args),args)

    def test_sqlite_radar_cache_refresh_and_failure_precedence(self):
        from contextlib import contextmanager
        import sqlite3
        import threading
        old, _ = modules()
        def replay(mod, seed, now, mode):
            db=sqlite3.connect(':memory:')
            sql='CREATE TABLE radar_cache (key TEXT PRIMARY KEY, updated REAL NOT NULL, payload TEXT NOT NULL)'
            db.execute(sql)
            if seed is not None:
                db.execute('INSERT INTO radar_cache VALUES(?,?,?)',('board',100,seed))
                db.commit()
            calls=[]
            @contextmanager
            def connect():
                calls.append('connect')
                if mode=='write_failure' and calls.count('connect')>1:
                    raise sqlite3.OperationalError('模拟写入失败')
                with db:
                    yield db
            def fetch():
                calls.append('fetch')
                if mode=='upstream':
                    raise ValueError('上游暂缺')
                if mode=='invalid' or mode=='write_failure':
                    return {'price':float('nan')}
                if mode=='list':
                    return [1,2]
                return {'rows':['测试'], 'stale':True, 'updated':87}
            client=mod.Radar(SimpleNamespace(lock=threading.Lock()),connect)
            try:
                with patch.object(mod.time,'time',return_value=now):
                    result=outcome(client.cached,'board',60,fetch)
                return result,db.execute('SELECT * FROM radar_cache').fetchall(),calls
            finally:
                db.close()
        for seed in [None,'{"name":"old","updated":30}','{"city":"上海"}'.encode('utf-16'),'[1,2]','broken']:
            for now in [99,159.999,160,230]:
                for mode in ['ok','upstream','invalid','list','write_failure']:
                    args=seed,now,mode
                    self.assertEqual(replay(radar,*args),replay(old,*args),args)
