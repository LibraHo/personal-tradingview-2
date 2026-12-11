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
        for name in ('EMA', 'ATR', 'EXPMA', 'DEMA', 'TEMA', 'TRIX', 'PPO', 'KC', 'SUPERTREND'):
            # Exercise the per-series path when full OHLCV dispatch is unavailable.
            with (self.subTest(name=name), patch.object(indicators, 'native_directional', None),
                  patch.object(advanced_indicators, 'native_advanced', None)):
                with patch.object(indicator_math, '_native_smooth', None):
                    reference = indicators.calculate(bars, name)
                with patch.object(indicator_math, '_native_smooth', wraps=smooth) as native:
                    self.assertEqual(indicators.calculate(bars, name), reference)
                    self.assertTrue(native.called)

    def test_rsi_scanner_entry_preserves_v1_types_and_float_bits(self):
        import os
        from pathlib import Path
        from nasmarket_scan_native import rsi
        reference = indicators
        if directory := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = importlib.util.spec_from_file_location('app._v1_rsi', Path(directory)/'app/indicators.py')
            reference = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reference)
        for prices in ([], [1.], [0., -0., 1., 1., -2., 4.], [1e20, 2., -1e20],
                       [math.sin(i/7)*29+i/9 for i in range(512)], [2**61, 2**61+1, 2**61-1]):
            bars = [dict(open=v, high=v, low=v, close=v, volume=1.) for v in prices]
            for period in (1, 2, 14, 2000):
                with patch.object(indicators, 'native_rsi', None), patch.object(indicator_math, '_native_smooth', None):
                    expected = reference.calculate(bars, 'RSI', {'period':period})['main']
                with patch.object(indicators, 'native_rsi', wraps=rsi) as native:
                    actual = indicators.calculate(bars, 'RSI', {'period':period})['main']
                    native.assert_called_once()
                exact = lambda seq: [(type(v), v.hex() if type(v) is float else v) for v in seq]
                self.assertEqual(exact(actual), exact(expected))

    def test_atr_dmi_complete_lines_and_seed_types(self):
        import os
        from pathlib import Path
        from nasmarket_scan_native import directional
        reference = indicators
        if directory := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = importlib.util.spec_from_file_location('app._v1_directional', Path(directory)/'app/indicators.py')
            reference = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reference)
        for values in ([], [0., -0., 0.], [1., 1., 2., -3., -5., 11.],
                       [math.sin(i)*100 for i in range(512)], [2**61, 2**61+1]):
            bars = [dict(open=v, close=v, high=v+i%4, low=v-i%5, volume=1.) for i,v in enumerate(values)]
            for name in ('ATR','DMI'):
                for n in (1, 14, 2000):
                    params = {'period': n, 'multiplier': -1.5}
                    with patch.object(indicators, 'native_directional', None), patch.object(indicator_math, '_native_smooth', None):
                        expected = reference.calculate(bars, name, params)
                    with patch.object(indicators, 'native_directional', wraps=directional) as native:
                        actual = indicators.calculate(bars, name, params)
                        native.assert_called_once()
                    self.assertEqual(actual.keys(), expected.keys())
                    for line in actual:
                        exact = lambda seq: [(type(v), v.hex() if type(v) is float else v) for v in seq]
                        self.assertEqual(exact(actual[line]), exact(expected[line]), (name,n,line))

    def test_bollinger_windows_match_v1_libm_rounding_and_overflow(self):
        import os
        import random
        from pathlib import Path
        from nasmarket_scan_native import bollinger
        reference = indicators
        if directory := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = importlib.util.spec_from_file_location('app._v1_bollinger', Path(directory)/'app/indicators.py')
            reference = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reference)
        rng = random.Random(114)
        for values in ([], [0., -0., 0.], [1., 1., -3., 7., 1.e15],
                       [rng.uniform(-1e9, 1e9) for _ in range(512)], [2**61, 2**61+1]):
            bars = [dict(open=v, close=v, high=v, low=v, volume=1.) for v in values]
            for period in (1,2,14,2000):
                params = dict(period=period,stddev=-1.5)
                with patch.object(indicators, '_native_bollinger', None), patch.object(indicators, '_native_sma', None):
                    expected = reference.calculate(bars,'BOLL',params)
                with patch.object(indicators, '_native_bollinger', wraps=bollinger) as native:
                    actual = indicators.calculate(bars,'BOLL',params)
                    native.assert_called_once()
                for name in ('mid','upper','lower'):
                    bits = lambda seq: [None if v is None else v.hex() for v in seq]
                    self.assertEqual(bits(actual[name]), bits(expected[name]))
        extreme = [dict(open=v, close=v, high=v, low=v, volume=1.) for v in [1e200, -1e200]]
        with patch.object(indicators, '_native_bollinger', bollinger), self.assertRaises(OverflowError):
            indicators.calculate(extreme, 'BOLL', {'period':2})
