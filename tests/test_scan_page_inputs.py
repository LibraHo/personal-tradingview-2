"""Fixed V1 comparison for historical pages and real-time corrections."""
import importlib.util
import math
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_history


class ScanPageTests(unittest.IsolatedAsyncioTestCase):
    @classmethod
    def setUpClass(cls):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            raise unittest.SkipTest('requires frozen scan history reader')
        spec = importlib.util.spec_from_file_location('app._prior_scan_history_rows', Path(root, 'app/scan_history.py'))
        cls.prior = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.prior)

    async def run_pages(self, module, pages):
        series = module.ScanBars(SimpleNamespace(), 'US.BRK.B', '1m', 'regular', '1m', False, {}, None)
        events = []

        async def calendar(time):
            events.append(('calendar', repr(time)))

        def annotate(rows, *args):
            events.append(('raw', list(map(id, rows))))
            return rows

        series.extend_calendar = calendar
        with patch.object(module, 'annotate', annotate):
            for page in pages:
                try:
                    await series.merge(page)
                except Exception as error:
                    events.append((type(error).__name__, str(error)))
                events.append((list(series.native), list(map(id, series.native.values())), list(map(id, series)), series.cursor))
        return events

    async def test_validation_order_ordering_corrections_and_page_identity(self):
        def bar(time, **extra):
            return dict(time=time, open=1, high=3, low=0, close=.25, **extra)

        class Record(dict):
            pass

        ordered = [bar(i) for i in range(10, 30)]
        for pages in ([[], ordered, [bar(23, provider='corrected')], [bar(i) for i in (8, 7, 6)], []],
                      [[bar(3), bar(1), bar(3.), bar(True), bar(2.4), bar(2**60), bar(2**60+1)]],
                      [[Record(bar(0)), Record(bar(1)), Record(bar(3/2))]],
                      [ordered, [bar(0), {**bar(1), 'close': math.nan}, bar(-5)], [bar(42)]],
                      [[bar(10**450)]], [[bar(False), bar(True)]], [[{'time': 3}]], [[bar(math.inf)]],
                      [[bar(1), {**bar(0), 'open': '12'}]], [[{**bar(99), 'low': None}]]):
            self.assertEqual(await self.run_pages(scan_history, pages), await self.run_pages(self.prior, pages))

    def test_deadlines_and_latest_close_against_v1(self):
        from datetime import datetime, timedelta
        from zoneinfo import ZoneInfo
        from nasmarket_scan_native import scan_history_limits

        day_types = ['WHOLE', 'MORNING', 'AFTERNOON', None, 'CLOSED', 'WHOLE']
        for symbol, tz in [('US.BRK.B', 'America/New_York'), ('SH.600000', 'Asia/Shanghai')]:
            for origin in ('2026-03-06', '2026-10-30', '2025-12-29'):
                first = datetime.fromisoformat(origin).replace(tzinfo=ZoneInfo(tz))
                days = {(first + timedelta(days=i)).date().isoformat(): kind for i, kind in enumerate(day_types)}
                for offset in (-1, 0, 1, 3, 5, 7):
                    for minute in (0, 240, 570, 631, 690, 780, 900, 960, 1020, 1200):
                        now = (first + timedelta(days=offset, minutes=minute)).timestamp() - .000001
                        for mode in ('regular', 'extended', 'all'):
                            for period in ('1m', '60m', '120m', '240m', '1d', '1w', '1mo'):
                                source = '60m' if symbol.startswith('US.') and period in ('120m', '240m') else period
                                for live in (False, True):
                                    new = scan_history_limits(days, symbol, period, source, mode, now, live)
                                    expected = (self.prior.next_change(days, symbol, source, mode, now, live),
                                                self.prior.due_close(days, symbol, period, mode, now),
                                                self.prior.due_close(days, symbol, source, mode, now))
                                    self.assertEqual(new, expected, (symbol, origin, minute, period, mode, live))
                                    self.assertEqual(type(new[0]), type(expected[0]))

    def test_calendar_label_compatibility_and_failure_order(self):
        from datetime import datetime, timezone
        now = datetime(2026, 7, 2, 15, tzinfo=timezone.utc).timestamp()
        for days in ({}, {'2026-W27-4': 'WHOLE'}, {'20260702': 'MORNING'},
                     {'2026-07-02T04:30:00.12345': 'WHOLE'}, {'bad': 'CLOSED'},
                     {'2026-07-02': 'WHOLE', 'bad': 'WHOLE'}):
            for name in ('due_close', 'next_change'):
                args = (days, 'US.A', '15m', 'all', now) + ((True,) if name == 'next_change' else ())
                def call(module):
                    try:
                        result = getattr(module, name)(*args)
                        return type(result), result
                    except Exception as error:
                        return type(error), str(error)
                self.assertEqual(call(scan_history), call(self.prior), (days, name))
