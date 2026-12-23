"""Production binding and security regression for native analysis orchestration."""
import asyncio
import json
import tempfile
import time
import unittest
from datetime import datetime
from types import SimpleNamespace
from unittest.mock import patch
from zoneinfo import ZoneInfo

from fastapi import FastAPI, HTTPException
from fastapi.testclient import TestClient
import nasmarket_scan_native as native
from app import market_analysis as market
from test_chan_scan import fixture


def rows():
    return [[x[k] for k in market.COLUMNS] for x in fixture()[:99]]


def sample(chart,period,limit,before=None):
    return dict(period=period,mode='regular',provider='离线测试',adjustment='none',
                series_revision='修订1',bars=[] if before is not None else rows(),
                stale=False,has_more=False,expanded=True,tail_confirmed=True)


class NativeAnalysis(unittest.TestCase):
    def test_closed_frame_review_key_and_independent_optional_context(self):
        chart=market.AnalysisRequest(symbol='US.SPY',period='120m',chan_policy='strict',expanded=True,adjustment='none')
        original=sample(chart,chart.period,80)
        with patch.object(market,'sample',side_effect=sample):
            visual=market.stroke_analysis(chart,original,visual=True)
            audited=market.stroke_analysis(chart,original,audit=True,context=True)
            key=visual['structure']['key']
            self.assertEqual(key,audited['structure']['key'])
            self.assertEqual(audited['source']['count'],len(rows()))
            self.assertEqual(audited['source']['provider'],'离线测试')
            self.assertIn('multi_timeframe',audited['structure']['analysis'])
            self.assertNotIn('multi_timeframe',visual['structure']['analysis'])
            self.assertEqual(original['bars'],rows())  # caller frame unmodified
            same=market.stroke_analysis(chart.model_copy(update={'structure_key':key}),original)
            self.assertEqual(same['structure']['key'],key)
            with self.assertRaises(HTTPException) as wrong:
                market.stroke_analysis(chart.model_copy(update={'structure_key':'0'*64}),original)
            self.assertEqual(wrong.exception.status_code,409)

    def test_endpoint_integrity_rejected_before_evidence(self):
        chart=market.Chart(symbol='US.SPY',period='1m',chan_policy='strict')
        original=sample(chart,'1m',80)
        anchor=market.report_anchors
        def corrupt(bars,six):
            points=anchor(bars,six)
            return [(0,2)]*len(points)
        with patch.object(market,'sample',side_effect=sample),patch.object(market,'report_anchors',side_effect=corrupt),patch.object(market,'structure_evidence') as evidence:
            with self.assertRaises(HTTPException) as wrong:
                market.stroke_analysis(chart,original)
            self.assertEqual(wrong.exception.status_code,409)
            evidence.assert_not_called()

    def test_context_never_uses_invalid_source_and_future_bars(self):
        chart=market.Chart(symbol='US.SPY',period='120m',chan_policy='strict')
        data=rows();end=data[-1][0]
        structure={'analysis':{'suggested_periods':['1m','5m','15m','30m'],'pens':[{'from':data[0][0],'to':end}]},'as_of':end,'stale':False}
        source=dict(period='120m',mode='regular',provider='offline',adjustment='none')
        def lower(chart,p,limit,before=None):
            f=dict(period=p,mode='regular',provider='offline',adjustment='none',bars=data+[[end+60,200,200,200,200,1]],stale=False,tail_confirmed=True)
            if p=='5m':f['provider']='other'
            if p=='15m':f['stale']=True
            if p=='30m':f['bars']=[data[1],data[0]]
            return f
        with patch.object(market,'sample',side_effect=lower):
            result=market.lower_context(chart,source,structure)
        self.assertEqual([v['status'] for v in result],['observed','incompatible','unavailable','unavailable'])
        self.assertEqual(result[0]['as_of'],end)
        with patch.object(market,'sample') as fetched:
            structure['stale']=True
            self.assertEqual([x['status'] for x in market.lower_context(chart,source,structure)],['insufficient']*4)
            fetched.assert_not_called()

    def test_minute_retest_policy_uses_compatible_closed_prefix_only(self):
        upper=[[x[k] for k in market.COLUMNS] for x in fixture(minutes=5)[:99]]
        chart=market.Chart(symbol='US.SPY',period='5m',chan_policy='balanced')
        frame=dict(period='5m',mode='regular',provider='offline',adjustment='none',
                   series_revision='same',bars=upper,stale=False,has_more=False,expanded=True,tail_confirmed=True)
        lower=[]
        for a,b in zip(upper,upper[1:]):
            for i in range(5):
                v=a[4]+(b[4]-a[4])*i/5
                lower.append([a[0]+60*i,v,v,v,v,10])
        lower.append(upper[-1])
        future=lower+[[upper[-1][0]+60,1e6,1e6,1e6,1e6,99999]]
        def run(policy, data, stale=False, provider='offline'):
            calls=[]
            def read(chart,period,limit,before=None):
                calls.append((period,limit,before))
                if before is not None:return dict(frame,bars=[],has_more=False)
                return dict(frame,period='1m',bars=data,provider=provider)
            with patch.object(market,'sample',side_effect=read):
                proof=market.stroke_analysis(chart.model_copy(update={'chan_policy':policy}),dict(frame,stale=stale))['structure']
            return proof,calls
        strict,calls=run('strict',lower)
        self.assertTrue(strict['retests']);self.assertFalse(any(p=='1m' for p,_,_ in calls))
        stale,calls=run('balanced',lower,stale=True)
        self.assertTrue(stale['stale']);self.assertFalse(any(p=='1m' for p,_,_ in calls))
        mismatch,calls=run('balanced',lower,provider='other')
        self.assertIn(('1m',1000,None),calls)
        self.assertEqual(mismatch['retests'],strict['retests'])
        observed,calls=run('balanced',lower)
        self.assertIn(('1m',1000,None),calls)
        extended,_=run('balanced',future)
        self.assertEqual(observed,extended)

    def test_preflight_clock_and_reference_policy(self):
        chart=market.AnalysisRequest(symbol='US.SPY',period='5m',references=['15m'])
        def frame(body,p,limit,before=None):
            start=int(datetime(2026,3,9,9,30,tzinfo=ZoneInfo('America/New_York')).timestamp())
            width=int(p[:-1])*60
            bars=[[start+i*width,10,11,9,10.25,1] for i in range(limit)]
            if p=='15m':bars[4][0]=bars[3][0]
            return dict(bars=bars,stale=p=='15m')
        with patch.object(market,'sample',side_effect=frame):
            result=market.data_check(chart)
            self.assertEqual(result['counts'],{'5m':80,'15m':40})
            self.assertIn('15m · 行情缓存过期',result['issues'])
            self.assertIn('15m · 时间重复或倒序',result['issues'])
            with self.assertRaises(HTTPException) as invalid:
                market.data_check(chart.model_copy(update={'references':['1m']}))
            self.assertEqual(invalid.exception.status_code,422)


class ActualAnalysisRoutes(unittest.TestCase):
    def test_chart_and_tls_structure_share_review_key(self):
        from app import main
        from test_trade_api import TradeApiTests
        trade=TradeApiTests();trade.setUp();self.addCleanup(trade.tearDown)
        query=dict(symbol='US.SPY',period='120m',adjustment='none')
        self.assertEqual(trade.client.get('/api/trade/market-analysis/structure',params=query).status_code,401)
        trade.setup_account()
        chart=TestClient(main.app)
        with patch.dict('os.environ',{'TRUSTED_USER_HEADER':'x-fixture-user'}),patch.object(market,'sample',side_effect=sample):
            self.assertEqual(chart.get('/api/market-analysis/structure',params=query).status_code,401)
            view=chart.get('/api/market-analysis/structure',params=query,headers={'x-fixture-user':'viewer'})
            tls=trade.client.get('/api/trade/market-analysis/structure',params=query)
            view.raise_for_status();tls.raise_for_status()
            self.assertEqual(view.json(),tls.json())
            overlay=chart.get('/api/market-analysis/structure',params={**query,'overlay':'true'},headers={'x-fixture-user':'viewer'})
            overlay.raise_for_status()
            self.assertEqual(overlay.json()['structure']['key'],view.json()['structure']['key'])
            self.assertEqual(overlay.json()['source_bar'],rows()[-1][0])

    def test_native_worker_and_http_share_queue_and_validation(self):
        app=FastAPI();market.install(app,None,path='/api/market-analysis',synchronous=False)
        client=TestClient(app);handlers=app.state.analysis_handlers
        body={'symbol':'US.SPY','period':'120m','drawing_focus':'strokes','references':[],'adjustment':'none'}
        with patch.object(market,'sample',side_effect=sample):
            bad={'symbol':'US.SPY','period':'not-real'}
            with self.assertRaises(HTTPException) as invalid:
                asyncio.run(native.analysis_dispatch(handlers,'submit',[bad,None]))
            self.assertEqual(invalid.exception.status_code,422)
            self.assertEqual({'detail':invalid.exception.detail},client.post('/api/market-analysis/jobs',json=bad).json())
            job=asyncio.run(native.analysis_dispatch(handlers,'submit',[body,None]))['id']
            for _ in range(100):
                result=asyncio.run(native.analysis_dispatch(handlers,'poll',[job]))
                response=json.loads(result.body)
                if response['state']!='running':break
                time.sleep(.01)
            self.assertEqual(response['state'],'done',response)
            self.assertEqual(response,client.get('/api/market-analysis/jobs/'+job).json())
            http=client.post('/api/market-analysis/jobs',json=body).json()['id']
            for _ in range(100):
                result=asyncio.run(native.analysis_dispatch(handlers,'poll',[http]))
                alternate=json.loads(result.body)
                if alternate['state']!='running':break
                time.sleep(.01)
            self.assertEqual(alternate['state'],'done',alternate)
            self.assertEqual(response['result'],alternate['result'])


if __name__=='__main__':unittest.main()
