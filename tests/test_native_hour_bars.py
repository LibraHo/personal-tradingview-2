import importlib.util
import os
from pathlib import Path
import unittest
from datetime import datetime, timezone

from app import hour_bars


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeHourBarTests(unittest.TestCase):
    def setUp(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:self.skipTest('requires frozen V1 hourly aggregation')
        spec=importlib.util.spec_from_file_location('_v1_hours',Path(root)/'app/hour_bars.py')
        self.old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.old)

    def test_history_and_pushes_across_session_and_clock_changes(self):
        for day in ('2006-04-02', '2025-03-09', '2025-11-02', '2026-11-27'):
            start = int(datetime.fromisoformat(day).replace(tzinfo=timezone.utc).timestamp())
            stamps = range(start, start + 48*3600, 900)
            bars = [dict(time=t, open=i, high=i+1., low=i-2., close=i+0.5,
                         turnover=None if i == 30 else i*.75, volume=2**53+i)
                    for i, t in enumerate(stamps)]
            rows = list(reversed(bars)) + [dict(bars[7], close=1000., volume=None)]
            for period in ('120m', '240m'):
                for label in ('start', 'end'):
                    with self.subTest(day=day, period=period, label=label):
                        expected = self.old.aggregate_hours(rows, period, label)
                        actual = hour_bars.aggregate_hours(rows, period, label)
                        self.assertEqual(actual, expected)
                        self.assertEqual([self.old.hour_bucket(t, period, label) for t in stamps],
                                         [hour_bars.hour_bucket(t, period, label) for t in stamps])
                        self.assertTrue(all(type(b['volume']) is int for b in actual if b['volume'] is not None))


    def test_iterators_fractional_times_and_unusual_widths(self):
        from collections import UserDict
        from decimal import Decimal
        def observe(fn,*args):
            try:return 'ok',fn(*args)
            except Exception as exc:return type(exc).__name__,str(exc)
        for stamp in (False, -3600.25, 0, 0.8, 1730606400.5, None, 2**68):
            for period in ('120m','240m','90m','-5m','0m','bad','1_5m'):
                for label in ('start','end'):
                    self.assertEqual(observe(hour_bars.hour_bucket,stamp,period,label),
                                     observe(self.old.hour_bucket,stamp,period,label))
        base=dict(open=Decimal('1.5'),high=Decimal('2'),low=0,close=2,volume=2**90,turnover=None)
        rows=[UserDict(base,time=t) for t in (0,0.5,1.5,3300,3600)]
        rows.append(UserDict(base,time=1.5,volume=2**99))
        for period in ('120m','90m','0m','bad'):
            self.assertEqual(observe(hour_bars.aggregate_hours,iter(rows),period),
                             observe(self.old.aggregate_hours,iter(rows),period))
