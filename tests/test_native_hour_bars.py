import importlib.util
import unittest
from contextlib import ExitStack
from datetime import datetime, timezone
from unittest.mock import patch

from app import hour_bars


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeHourBarTests(unittest.TestCase):
    def test_history_and_pushes_across_session_and_clock_changes(self):
        from nasmarket_scan_native import aggregate_hours, hour_bucket
        for day in ('2006-04-02', '2025-03-09', '2025-11-02', '2026-11-27'):
            start = int(datetime.fromisoformat(day).replace(tzinfo=timezone.utc).timestamp())
            stamps = range(start, start + 48*3600, 900)
            bars = [dict(time=t, open=i, high=i+1., low=i-2., close=i+0.5,
                         turnover=None if i == 30 else i*.75, volume=2**53+i)
                    for i, t in enumerate(stamps)]
            rows = list(reversed(bars)) + [dict(bars[7], close=1000., volume=None)]
            for period in ('120m', '240m'):
                for label in ('start', 'end'):
                    with self.subTest(day=day, period=period, label=label), ExitStack() as stack:
                        stack.enter_context(patch.object(hour_bars, '_native_bucket', None))
                        stack.enter_context(patch.object(hour_bars, '_native_aggregate', None))
                        expected = hour_bars.aggregate_hours(rows, period, label)
                        actual = aggregate_hours(rows, period, label == 'end')
                        self.assertEqual(actual, expected)
                        self.assertEqual([hour_bucket(t, period, label == 'end') for t in stamps],
                                         [hour_bars.hour_bucket(t, period, label) for t in stamps])
                        self.assertTrue(all(type(b['volume']) is int for b in actual if b['volume'] is not None))
