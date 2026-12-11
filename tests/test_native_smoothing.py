import importlib.util
import math
import unittest
from unittest.mock import patch

from app import advanced_indicators, indicator_math, indicators


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeSmoothingTests(unittest.TestCase):
    def test_rounding_seed_and_gap_semantics(self):
        from nasmarket_scan_native import smooth
        prices = [None, -0.0, math.nextafter(1., 2.), 1e16, -1e16, 0.25, None, 2., 4., 8.]
        for operation, calculate in [('delta', advanced_indicators.ema), ('weighted', indicators.ema),
                                     ('rma', advanced_indicators.rma)]:
            for period in (1, 3, 2000):
                with self.subTest(operation=operation, period=period):
                    with patch.object(indicator_math, '_native_smooth', None):
                        reference = calculate(prices, period)
                    actual = smooth(prices, period, operation)
                    self.assertEqual([x.hex() if x is not None else None for x in actual],
                                     [x.hex() if x is not None else None for x in reference])
        self.assertIsNone(smooth([2**60, 2**60 + 1], 3, 'delta'))
        with patch.object(indicator_math, '_native_smooth', smooth):
            self.assertIs(type(advanced_indicators.ema([2**60, 1.0], 3)[0]), int)

    def test_indicator_entry_points(self):
        from nasmarket_scan_native import smooth
        bars = [dict(open=v, high=v+1, low=v-1, close=v, volume=10.)
                for v in [100.0 + math.sin(i) for i in range(90)]]
        for name in ('EMA', 'MACD', 'ATR', 'EXPMA', 'DEMA', 'TEMA', 'TRIX', 'PPO', 'KC', 'SUPERTREND'):
            with self.subTest(name=name):
                with patch.object(indicator_math, '_native_smooth', None):
                    reference = indicators.calculate(bars, name)
                with patch.object(indicator_math, '_native_smooth', wraps=smooth) as native:
                    self.assertEqual(indicators.calculate(bars, name), reference)
                    self.assertTrue(native.called)
