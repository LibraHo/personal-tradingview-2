import importlib.util
import itertools
import unittest
from datetime import date, timedelta
from unittest.mock import patch

from app import chart_projection


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeChartGridTests(unittest.TestCase):
    def test_calendar_projection_matches_the_chart_reference(self):
        from nasmarket_scan_native import chart_grid
        for anchor in (date(2025, 3, 5), date(2026, 10, 30), date(2026, 12, 30)):
            days = {str(anchor + timedelta(days=i)): ('WHOLE', 'MORNING', 'AFTERNOON', 'CLOSED')[i % 4]
                    for i in reversed(range(-2, 36))}
            for market, period, mode, label in itertools.product(
                ('US', 'CN'), ('1m', '60m', '120m', '240m', '1d', '1w', '1mo'),
                ('all', 'extended', 'regular'), ('start', 'end', 'date'),
            ):
                with self.subTest(anchor=anchor, market=market, period=period, mode=mode, label=label):
                    with patch.object(chart_projection, '_native_grid', None):
                        expected = chart_projection.chart_grid(days, market, period, mode, label, anchor)
                    self.assertEqual(chart_grid(days, market, period, mode, label, str(anchor)), expected)
