import importlib.util
import math
import sys
import unittest
from unittest.mock import patch

from app import indicators
from app.scan_engine import evaluate


def reference_sma(prices, period):
    out = [None] * len(prices)
    for end in range(period, len(prices) + 1):
        window = prices[end-period:end]
        if all(price is not None for price in window):
            out[end-1] = sum(window) / period
    return out


@unittest.skipUnless(
    sys.implementation.name == 'cpython'
    and sys.version_info[:2] in ((3, 11), (3, 12))
    and importlib.util.find_spec('nasmarket_scan_native') is not None,
    'optional Rust SMA wheel requires CPython 3.11 or 3.12',
)
class NativeSMATests(unittest.TestCase):
    def setUp(self):
        from nasmarket_scan_native import sma
        native = patch.object(indicators, '_native_sma', wraps=sma)
        self.native = native.start()
        self.addCleanup(native.stop)

    def test_exact_floats_preserve_warmup_gaps_and_rounding(self):
        prices = [-0.0, 1e16, 1.0, -1e16, None, 100.0, math.nextafter(100.0, math.inf)]
        for period in (1, 2, 3, 7):
            with self.subTest(period=period):
                expected = reference_sma(prices, period)
                self.assertEqual(indicators.sma(prices, period), expected)
        self.assertEqual(self.native.call_count, 4)
        self.assertIsNotNone(self.native(prices, 3, sys.version_info[:2] == (3, 12)))

    def test_unsupported_numbers_use_python_sum(self):
        class CustomPrice(float):
            pass

        for prices in ([2**60, 2**60 + 1], [1.0, CustomPrice(3)], [float('inf'), 2.0]):
            with self.subTest(prices=prices):
                self.assertEqual(indicators.sma(prices, 2), reference_sma(prices, 2))
                self.assertIsNone(self.native(prices, 2, sys.version_info[:2] == (3, 12)))

    def test_full_scan_results_match_at_crossover_and_equal_price(self):
        prices = [100.0, 100.0, math.nextafter(100.0, math.inf), 103.0, 99.0, 105.0]
        bars = [dict(time=i, close_time=i + 1, confirmed=True, open=price, high=price,
                     low=price, close=price, volume=100.0)
                for i, price in enumerate(prices)]
        plan = {'periods': ['1d'], 'lookback': 4, 'rules': [
            {'left': {'name': 'PRICE', 'line': 'close'}, 'op': 'cross_above',
             'right': {'name': 'SMA', 'line': 'main', 'params': {'period': 2}}},
        ]}
        actual = evaluate({'1d': bars}, plan, '1d', strict=True)
        with patch.object(indicators, '_native_sma', None):
            expected = evaluate({'1d': bars}, plan, '1d', strict=True)
        self.native.assert_called_once()
        self.assertTrue(any(decision['match'] for decision in actual))
        self.assertEqual(actual, expected)
