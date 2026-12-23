"""Compare the real installed HTTP callbacks with the private native worker frames.
No sockets, external providers, credentials, model calls or trades.
"""
import asyncio
import json
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from fastapi.testclient import TestClient
import nasmarket_scan_native as native
from app import market_analysis as market
from test_market_analysis_orchestration import sample
import test_scan_api


class CanonicalReads(unittest.TestCase):
    def test_structure_chart_and_trade_workers(self):
        from app import main
        from test_trade_api import TradeApiTests
        trade=TradeApiTests();trade.setUp();self.addCleanup(trade.tearDown)
        trade.setup_account()
        chart=TestClient(main.app);self.addCleanup(chart.close)
        with patch.dict('os.environ', {'TRUSTED_USER_HEADER':'x-fixture-user'}), patch.object(market, 'sample', side_effect=sample):
            for query, args in [
                (dict(symbol='US.SPY',period='120m'), ['US.SPY','120m','regular',None,False,'balanced',False,False]),
                (dict(symbol='US.SPY',period='120m',adjustment='none',six='true',chan_policy='strict',overlay='true',context='true'),
                 ['US.SPY','120m','regular','none',True,'strict',True,True]),
            ]:
                for client,path,headers in [
                    (chart,'/api/market-analysis/structure',{'x-fixture-user':'viewer'}),
                    (trade.client,'/api/trade/market-analysis/structure',{}),
                ]:
                    http=client.get(path,params=query,headers=headers)
                    self.assertEqual(http.status_code,200,http.text[:300])
                    callback=asyncio.run(native.analysis_dispatch(client.app.state.analysis_handlers,'structure',args))
                    self.assertEqual(http.content,callback.body)
                    self.assertEqual(http.headers['cache-control'],callback.headers['cache-control'])
                    wire=native.worker_reply(callback,False)
                    self.assertEqual(int.from_bytes(wire[:2],'big'),200)
                    self.assertEqual(wire[2:],http.content)
            for client,path,headers in [
                (chart,'/api/market-analysis/structure',{'x-fixture-user':'viewer'}),
                (trade.client,'/api/trade/market-analysis/structure',{}),
            ]:
                with patch.object(market,'stroke_analysis',side_effect=HTTPException(409,'fixture conflict')):
                    http=client.get(path,params=dict(symbol='US.SPY',period='120m'),headers=headers)
                    with self.assertRaises(HTTPException) as err:
                        asyncio.run(native.analysis_dispatch(client.app.state.analysis_handlers,'structure',['US.SPY','120m','regular',None,False,'balanced',False,False]))
                    wire=native.worker_reply(err.exception,True)
                    self.assertEqual(int.from_bytes(wire[:2],'big'),http.status_code)
                    self.assertEqual(wire[2:],http.content)

    def test_public_chan_worker_and_bearer_route(self):
        fixture=test_scan_api.APITests();fixture.setUp();self.addCleanup(fixture.tearDown)
        host=SimpleNamespace(app=fixture.app)
        query=dict(symbol='US.SPY',period='120m',context='true',adjustment='none')
        with patch.object(market,'sample',side_effect=sample):
            for header in ({},{'Authorization':'Bearer wrong'}):
                res=fixture.client.get('/api/v1/chan',params=query,headers=header)
                self.assertEqual(res.status_code,401)
                self.assertEqual(res.headers['www-authenticate'],'Bearer')
            res=fixture.client.get('/api/v1/chan',params=query,headers=fixture.headers(fixture.read))
            self.assertEqual(res.status_code,200,res.text[:300])
            args=['US.SPY','120m','regular','none',False,True]
            worker=asyncio.run(native.market_dispatch(host,'chan',args))
            self.assertEqual(worker.body,res.content)
            self.assertEqual(worker.headers['cache-control'],'private, no-store')
            self.assertEqual(set(json.loads(worker.body)),{'source','structure','audit','lookback'})
            self.assertEqual(native.worker_reply(worker,False)[2:],res.content)
            with self.assertRaises(HTTPException):
                native.market_dispatch(host,'chan',args[:-1])


if __name__=='__main__':unittest.main()
