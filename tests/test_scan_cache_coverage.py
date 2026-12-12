"""Compare cache reuse, tail fetches and final candles with the frozen scanner."""
from datetime import datetime, timedelta
import importlib.util
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zoneinfo import ZoneInfo

from app import scan_service


class ScanCacheCoverageTests(unittest.IsolatedAsyncioTestCase):
    @classmethod
    def setUpClass(cls):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            raise unittest.SkipTest('requires the frozen scanner')
        def archived(name):
            spec = importlib.util.spec_from_file_location('app._coverage_v1_' + name,
                                                         Path(root, 'app', name + '.py'))
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            return module
        cls.prior = archived('scan_service')
        history = archived('scan_history')
        sessions = archived('scan_session_data')
        for module in (cls.prior, history):
            module.extended_bars = sessions.extended_bars
            module.us_segments = sessions.us_segments
        cls.prior.ScanBars = history.ScanBars
        cls.prior.next_change = history.next_change
        cls.prior.due_close = history.due_close

    async def replay(self, module, symbol, period, mode, now, days, cache, tail, live, observed):
        calls = []
        async def fetch(*args):
            calls.append(args)
            return {'bars': tail}
        source = SimpleNamespace(market_data=SimpleNamespace(provider=SimpleNamespace(source_id='opend')),
                                 read_bars=lambda *args: cache, scan_tail=fetch,
                                 sync_state=lambda key: (7, now, now))
        if observed:
            source.read_scan_bars = source.read_bars
        service = SimpleNamespace(main=source, calendar=SimpleNamespace(days=lambda _: days))
        with patch('time.time', return_value=now):
            try:
                rows = await module.ScanService.load(service, symbol, period, live=live, mode=mode)
                return calls, (rows.valid_until, list(rows))
            except ValueError as error:
                return calls, str(error)

    async def test_aggregate_evidence_and_live_half_days(self):
        for symbol,zone in [('US.TEST','America/New_York'),('SH.600000','Asia/Shanghai')]:
            us = symbol.startswith('US.')
            day = datetime(2026, 11, 27, tzinfo=ZoneInfo(zone))
            days = {'2026-11-26':'WHOLE','2026-11-27':'MORNING','2026-11-30':'WHOLE'}
            def epoch(minutes):
                return (day + timedelta(minutes=minutes)).timestamp()
            observed_at = epoch(1440)
            for end_label in (False,True):
                intervals = ([(-240,240),(240,570),(570,780),(780,1020)] if us
                             else [(570,690),(780,900)])
                width = 60 if us else 120
                raw = []
                for shift in (-1440,0):
                    for start,end in intervals:
                        for t in range(start,end,width):
                            key = epoch(shift + (min(t+width,end) if end_label else t))
                            raw.append(dict(time=key, open=1, close=2, high=3, low=0, volume=10,
                                            bar_label='end' if end_label else 'start', observed_at=observed_at))
                for period,mode,minute in ([('120m','regular',782),('240m','regular',792),
                                           ('120m','extended',903),('240m','all',122)]
                                          if us else [('120m','regular',573),('120m','regular',691),
                                                      ('120m','regular',783),('120m','regular',905)]):
                    now = epoch(minute)
                    past = [b for b in raw if b['time']<=now]
                    missing = [b for b in past if b['time']!=past[-2]['time']]
                    stale = [{**b,'observed_at':0} if b['time']==past[-2]['time'] else b for b in past]
                    for cache, tail in [(past,[]),(missing,[]),(stale,[]),(stale,past)]:
                        for observed in (False, True):
                            args = (symbol,period,mode,now,days,cache,tail,True,observed)
                            with self.subTest(symbol=symbol,mode=mode,minute=minute,end=end_label,
                                              observed=observed,cache=len(cache),tail=len(tail)):
                                self.assertEqual(await self.replay(scan_service,*args),
                                                 await self.replay(self.prior,*args))

    async def test_tail_read_window_and_retry_contract(self):
        # Capture both storage and provider arguments. An empty provider response
        # also compares the exchange-local close timestamp in the final error.
        async def run(module, period, latest, retention, replies, legacy):
            now = datetime(2026, 11, 30, 16, 5, tzinfo=ZoneInfo('America/New_York')).timestamp()
            days = {'2026-11-25': 'WHOLE', '2026-11-27': 'MORNING', '2026-11-30': 'WHOLE'}
            calls = []

            def read(key, window, limit):
                calls.append(('read', key, window, limit))
                return []

            async def fetch(*args):
                calls.append(('tail', *args))
                reply = next(pages)
                if isinstance(reply, Exception):
                    raise reply
                return reply

            async def sleep(delay):
                calls.append(('sleep', delay))

            pages = iter(replies)
            source = SimpleNamespace(read_bars=read, sync_state=lambda key: (43, now, latest),
                                     retention_days=lambda *_: retention, scope_for=lambda *_: 'forward')
            setattr(source, 'bars' if legacy else 'scan_tail', fetch)
            service = SimpleNamespace(main=source, calendar=SimpleNamespace(days=lambda _: days))
            with patch('time.time', return_value=now), patch('asyncio.sleep', sleep):
                try:
                    rows = await module.ScanService.load(service, 'US.TEST', period)
                    return calls, list(rows)
                except (ValueError, ConnectionError) as error:
                    return calls, type(error).__name__, str(error)

        replies = [
            ({'bars': []}, {'bars': []}),
            ({'stale': True, 'history_notice': 'delay'}, {'stale': True, 'error': 'feed'}),
            ({'series_revision': 'changed'}, {'stale': True}),
            (ConnectionError('first'), ConnectionError('second')),
        ]
        for period in ('5m', '1d', '1w', '1mo'):
            for latest, retention in ((None, 8), (1790000000, 5), (1796036400, 1024)):
                for sequence in replies:
                    for legacy in (False, True):
                        args = period, latest, retention, sequence, legacy
                        with self.subTest(period=period, latest=latest, replies=sequence, legacy=legacy):
                            self.assertEqual(await run(scan_service, *args), await run(self.prior, *args))
