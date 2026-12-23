"""Offline production entry and compatibility tests for the Rust industry engine."""
import asyncio
import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from zoneinfo import ZoneInfo

from fastapi import FastAPI
from fastapi.testclient import TestClient
from app import industry_liquidity as m
from app.radar import Radar, install
from nasmarket_scan_native import (IndustrySchedule, industry_snapshot, industry_collect,
                                  industry_world_age, market_dispatch, scanner_dispatch, worker_reply)
from app.scan_io import drive


class FixtureRadar(Radar):
    def __init__(self, pages):
        self.pages = pages
        self.calls = []
        self.days = {f'2026-12-{n:02d}': 'WHOLE' for n in (1, 2, 3, 4, 7, 8, 9)}

    def heatmap(self, market, kind, page):
        if kind == 'liquidity':
            return super().heatmap(market, kind, page)
        self.calls.append((market, kind, page))
        return self.pages[page]

    def trading_days(self, ticker):
        return self.days


def row(code, turnover, **kw):
    return dict(symbol=code, turnover=turnover, **kw)


def page(*rows, **kw):
    return dict(rows=list(rows), **kw)


class NativeIndustry(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.now = datetime(2026, 12, 8, 15, 15, tzinfo=ZoneInfo('Asia/Shanghai'))

    def test_native_identity_and_page_order(self):
        self.assertIs(m.snapshot, industry_snapshot)
        self.assertIs(m.collect, industry_collect)
        radar = FixtureRadar({'': page(row('z', 100), row('invalid', -1), provider='opend', total=4, next_page='二'),
                              '二': page(row('a', 300, name='行业A', change=-2), row('none', None), provider='opend', total=4)})
        src, rows = m.snapshot(radar, 'CN', self.now)
        self.assertEqual(src, 'opend')
        self.assertEqual(list(rows), ['z', 'invalid', 'a', 'none'])
        self.assertEqual([v['share'] for v in rows.values()], [.25, None, .75, None])
        self.assertEqual(rows['a']['rise'], -2)
        self.assertEqual(radar.calls, [('CN', 'industry', ''), ('CN', 'industry', '二')])

    def test_snapshot_rejects_corrupt_or_partial_pages(self):
        first = page(row('a', 100), total=2, source='opend', next_page='b')
        examples = [
            (page(row('b', 100), total=2, provider='different'), '行业数据源发生变化'),
            (page(row('b', 100), total=3, source='opend'), '分页期间行业总数改变'),
            (page(row('a', 100), total=2, source='opend'), '行业代码缺失或重复'),
            (page(row('', 100), total=2, source='opend'), '行业代码缺失或重复'),
            (page(total=2, source='opend'), '行业分页不完整'),
            (page(row('b', 100), total=2, source='opend', stale=True), '行业数据过期'),
            (page(row('b', 100), total=2, source='opend', next_page='b'), '行业分页异常'),
        ]
        for later, error in examples:
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                m.snapshot(FixtureRadar({'': first, 'b': later}), 'CN', self.now)
        pages = {str(n): page(row(str(n), 100), next_page=str(n+1)) for n in range(55)}
        pages[''] = pages.pop('0')
        with self.assertRaisesRegex(ValueError, '行业分页异常'):
            m.snapshot(FixtureRadar(pages), 'CN', self.now)
        with self.assertRaisesRegex(ValueError, '无有效行业成交额'):
            m.snapshot(FixtureRadar({'': page(row('a', 0), row('b', float('nan')))}), 'CN', self.now)

    def test_close_cache_allowed_only_for_opend(self):
        now = self.now.replace(hour=18)
        closing = self.now.replace(hour=15, minute=1).timestamp()
        for provider in ('opend', 'eastmoney'):
            radar = FixtureRadar({'': page(row('a', 100), provider=provider, updated=closing)})
            if provider == 'opend':
                self.assertEqual(m.snapshot(radar, 'CN', now)[0], provider)
            else:
                with self.assertRaisesRegex(ValueError, '行业数据过期'):
                    m.snapshot(radar, 'CN', now)

    def test_collect_is_idempotent_and_no_failed_archive(self):
        radar = FixtureRadar({'': page(row('a', 100), next_page='b', total=2), 'b': page(total=2)})
        service = SimpleNamespace(db=lambda:self.db, radar=radar, calendar=SimpleNamespace(days=lambda _:radar.days))
        with self.assertRaisesRegex(ValueError, '行业分页不完整'):
            m.collect(service, 'CN', self.now)
        self.assertEqual(self.db.execute('SELECT count(*) FROM industry_daily').fetchone()[0], 0)
        radar.pages['b'] = page(row('b', 200), total=2)
        self.assertTrue(m.collect(service, 'CN', self.now))
        self.assertTrue(m.collect(service, 'CN', self.now))
        self.assertEqual(len(radar.calls), 4)  # no duplicate provider call
        self.assertEqual(self.db.execute('SELECT count(*) FROM industry_daily').fetchone()[0], 1)

    def test_legacy_archive_preserves_order_and_source_separation(self):
        self.db.execute(m.DDL)
        for n in range(1, 8):
            payload={'z':dict(symbol='z',name='中',turnover=n,share=.4,rise=None),
                     'a':dict(symbol='a',name='A',turnover=0,share=.6,rise=3)}
            self.db.execute('INSERT INTO industry_daily VALUES(?,?,?,?,?)', ('CN',f'2026-12-{n:02}', 'opend' if n!=6 else 'eastmoney',n,json.dumps(payload,ensure_ascii=False)))
        actual=m.history(lambda:self.db,'CN')['days']
        self.assertEqual([r['symbol'] for r in actual[0]['rows']], ['z','a'])
        self.assertIsNone(actual[0]['rows'][0]['change'])
        self.assertIsNone(actual[0]['rows'][0]['relative'])
        self.assertEqual(actual[4]['rows'][0]['rise'],None)
        self.assertAlmostEqual(actual[4]['rows'][0]['change'],.5)
        self.assertEqual(self.db.execute('SELECT count(*) FROM industry_daily').fetchone()[0],7)

    def test_schedule_retries_at_market_time_and_once_after_success(self):
        state=IndustrySchedule()
        self.assertFalse(state.due('CN',self.now.replace(minute=14)))
        self.assertTrue(state.due('CN',self.now))
        state.fail('CN',self.now)
        self.assertFalse(state.due('CN',self.now.replace(minute=19)))
        self.assertTrue(state.due('CN',self.now.replace(minute=20)))
        state.finish('CN',self.now)
        self.assertFalse(state.due('CN',self.now.replace(minute=21)))
        self.assertTrue(state.due('CN',self.now.replace(day=9)))
        self.assertTrue(state.cache_due(100))
        state.cache_finished(100)
        self.assertFalse(state.cache_due(1899))
        self.assertTrue(state.cache_due(1900))

    def test_world_quote_projection_and_cache_ttl(self):
        captured=[]
        rows=[dict(f12='NDX',f14='纳指',f2=100,f3=-.25,f124=175),
              dict(f12='HSI',f14='恒生',f2=200,f3=None,f124=None),
              dict(f12='SPX',f14='标普',f2='bad'),dict(f12='UNKNOWN',f2=50)]
        def cache(key,ttl,fetch,**kw):
            captured.append((key,ttl,kw['lock']))
            return fetch()
        with patch.object(m,'_eastmoney',return_value={'diff':dict(enumerate(rows))}) as fetch:
            result=m.world_report(SimpleNamespace(cached=cache))
        self.assertEqual([r['symbol'] for r in result['quotes']],['NDX','HSI'])
        self.assertEqual(result['quotes'][0]['change_percent'],-.25)
        self.assertIsNone(result['quotes'][1]['change_percent'])
        self.assertEqual(captured[0][0],'eastmoney:world:indices')
        self.assertIs(captured[0][2],m._world_lock)
        self.assertIn('100.NDX',fetch.call_args.args[0])
        self.assertEqual(industry_world_age(datetime(2026,12,18,16)),120)
        self.assertEqual(industry_world_age(datetime(2026,12,19,16)),86400)

    def test_prior_daily_archive_upgrades_only_missing_rise(self):
        self.db.execute(m.DDL);self.db.execute(m.BAR_DDL)
        self.db.execute('INSERT INTO industry_daily VALUES(?,?,?,?,?)',('CN','2026-12-14','opend',1,'{"z":{"name":"z"},"a":{"name":"a"}}'))
        self.db.execute('CREATE TABLE bars(scope,symbol,period,mode,origin,time,turnover,close)')
        stamp=int(datetime(2026,12,14,12,tzinfo=ZoneInfo('Asia/Shanghai')).timestamp())
        for n in range(2):
            for code in ('z','a'):
                self.db.execute("INSERT INTO bars VALUES('opend/qfq/2026-12-14',?,'1d','regular','opend',?,?,?)",(code,stamp-n*86400,200,100-n*10))
        prior={'z':dict(symbol='z',name='prior',turnover=987,share=.1,rise=None),
               'a':dict(symbol='a',name='prior A',turnover=123,share=.9,rise=12)}
        self.db.execute('INSERT INTO industry_bars_daily VALUES(?,?,?,?,?)',('CN','2026-12-14','OpenD 行业日线',2,json.dumps(prior)))
        m.archive_bars(lambda:self.db)
        source,captured,payload=self.db.execute("SELECT source,captured,payload FROM industry_bars_daily WHERE day='2026-12-14'").fetchone()
        actual=json.loads(payload)
        self.assertEqual((source,captured),('OpenD 行业日线',2))
        self.assertEqual(list(actual),['z','a'])
        self.assertAlmostEqual(actual['z']['rise'],(100/90-1)*100)
        self.assertEqual(actual['z']['turnover'],987)
        self.assertEqual(actual['z']['name'],'prior')
        self.assertEqual(actual['z']['share'],.1)
        self.assertEqual(actual['a'],prior['a'])

    def test_provider_retry_and_worker_recovery(self):
        with patch.object(m,'_eastmoney_fetch',side_effect=[OSError('timeout'),{'saved':1}]) as fetch, patch.object(m.time,'sleep') as sleeper:
            self.assertEqual(m._eastmoney('unused'), {'saved':1})
            self.assertEqual(fetch.call_count,2)
            self.assertEqual([x.args[0] for x in sleeper.call_args_list],[0,6])
        empty=lambda:dict(days=[],total=0,loaded=0,busy=False,updated=0,retry=0)
        def feed(path):
            if 'ulist' in path:
                return dict(diff=[dict(f12='BK1111',f14='一',f62=1,f124=1797233997),dict(f12='BK2222',f14='二',f62=2,f124=1797233997),dict(f12='BK3333',f14='三',f62=3,f124=1797233997)])
            if 'BK1111' in path:
                return dict(code='BK1111',klines=['2026-12-13,-20'])
            raise OSError('offline')
        with patch.object(m,'_flow_state',empty()),patch.object(m,'_flow_codes',return_value=['BK1111','BK2222','BK3333']),patch.object(m,'_eastmoney',feed),patch.object(m.time,'sleep'),patch.object(m.time,'time',return_value=1797234000):
            with patch.object(m.threading,'Thread') as thread:
                self.assertTrue(m.flow_report(lambda:self.db,True)['busy'])
                job=thread.call_args.kwargs
            job['target'](*job['args'])
            self.assertFalse(m._flow_state['busy'])
            self.assertEqual(m._flow_state['loaded'],1)
            self.assertIn('已保留',m._flow_state['error'])
            self.assertEqual(len(m._flow_state['days']),2)
            self.assertEqual(len(m._flow_state['days'][0]['rows']),3)
        with patch.object(m,'_flow_state',empty()),patch.object(m.time,'time',return_value=1797234001),patch.object(m.threading,'Thread') as thread:
            cached=m.flow_report(lambda:self.db,True)
            self.assertFalse(cached['busy']);self.assertEqual(cached['loaded'],1)
            self.assertGreater(cached['retry_after'],0);thread.assert_not_called()


class RouteEntry(unittest.TestCase):
    def test_http_entry_and_worker_entry(self):
        with tempfile.TemporaryDirectory() as tmp:
            dbpath=Path(tmp)/'market.sqlite3'
            @contextmanager
            def factory():
                conn=sqlite3.connect(dbpath)
                try:
                    with conn:
                        yield conn
                finally:
                    conn.close()
            radar=FixtureRadar({'':page(row('z',50),row('a',150),provider='opend',total=2)})
            mock=SimpleNamespace(db=factory,radar=radar,calendar=SimpleNamespace(days=lambda _:radar.days))
            m.collect(mock,'CN',datetime(2026,12,8,15,15,tzinfo=ZoneInfo('Asia/Shanghai')))
            app=FastAPI()
            install(app,None,factory,opend_radar=radar)
            client=TestClient(app)
            response=client.get('/api/radar/liquidity',params={'market':'CN'})
            self.assertEqual(response.status_code,200)
            expected=response.json()
            self.assertEqual(expected['days'][0]['rows'][0]['share'],.25)
            via_heatmap=client.get('/api/radar/heatmap',params={'market':'CN','kind':'liquidity'})
            self.assertEqual(via_heatmap.status_code,200);self.assertEqual(via_heatmap.json(),expected)
            self.assertEqual(client.get('/api/radar/liquidity',params={'market':'HK'}).json(),{'detail':'未知市场'})
            gate=client.get('/api/radar/heatmap',params={'market':'CN','kind':'liquidity','page':'flows'})
            self.assertEqual(gate.status_code,422);self.assertIn('未提供行业净流入',gate.json()['detail'])
            # The private worker uses exactly the same registered adapter and
            # Rust function. Invoke the route callback off the asyncio thread.
            async def dispatcher(method,args):
                return await drive(scanner_dispatch(SimpleNamespace(radar=radar),app.state,None,None,None,ValueError,method,tuple(args)))
            app.state.scanner_dispatch=dispatcher
            host=SimpleNamespace(app=app)
            payload=asyncio.run(market_dispatch(host,'radar',['heatmap','CN','liquidity','']))
            self.assertEqual(payload,expected)
            self.assertEqual(worker_reply(payload,False), b'\x00\xc8'+response.content)


if __name__=='__main__': unittest.main()
