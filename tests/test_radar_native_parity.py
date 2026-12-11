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
    if not (root := os.getenv('NAS_MARKET_V1_REFERENCE')):
        return radar, market_analytics
    package=ModuleType('_v1_board_reference')
    package.__path__=[str(Path(root)/'app')]
    sys.modules[package.__name__]=package
    return tuple(importlib.import_module(package.__name__+'.'+name) for name in ('radar','market_analytics'))


def outcome(fn,*args):
    try:
        return 'ok',fn(*args)
    except Exception as exc:
        return type(exc).__name__,str(exc)


@unittest.skipUnless(radar._native_breadth and radar._native_rows and market_analytics._native_ladder,'requires Rust market radar')
class RadarParity(unittest.TestCase):
    def test_exchange_breadth(self):
        prior,_=modules()
        def compare(data):
            with patch.object(radar,'_native_breadth',None):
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
            with patch.object(radar,'_native_rows',None):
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
            with patch.object(market_analytics,'_native_ladder',None):
                expected=outcome(prior.ladder,*args)
            self.assertEqual(outcome(market_analytics.ladder,*args),expected,index)

    def test_us_breadth_daily_history_and_failures(self):
        _,prior=modules()
        self.assertTrue(market_analytics._native_sample and market_analytics._native_totals)
        symbols=['US.TEST'+str(i) for i in range(14)]
        sizes=[0,1,49,50,51,52,251,252,253,254,377]
        async def replay(mod,n,empty):
            reads=[]
            async def load(code,period):
                reads.append((code,period))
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
                if index==13: raise RuntimeError('测试源未授权')
                return rows
            service=SimpleNamespace(watchlists=lambda:dict(groups=[{'symbols':[] if empty else symbols+symbols+['US.BK1','SH.600000']}]),
                                    main=SimpleNamespace(),load=load)
            state={'done':0}
            data=await mod.Analytics.us(SimpleNamespace(service=service),state)
            return data,state,reads
        for n in range(len(sizes)):
            for empty in [True,False]:
                with patch.multiple(market_analytics,_native_sample=None,_native_totals=None):
                    expected=asyncio.run(replay(prior,n,empty))
                self.assertEqual(asyncio.run(replay(market_analytics,n,empty)),expected,(n,empty))

    def test_eastmoney_pages_and_coverage(self):
        _,prior=modules()
        self.assertTrue(market_analytics._native_pool)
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
                with patch.object(market_analytics,'_native_pool',None):
                    expected=replay(prior,pages,endpoint)
                self.assertEqual(replay(market_analytics,pages,endpoint),expected,(endpoint,i))
