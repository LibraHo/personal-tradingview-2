"""Exact V1 JSON serialization through real Python and Rust indicator entry points."""
import importlib
import json
import math
import unittest
from unittest.mock import patch

from app import advanced_indicators as current
from test_order_preview_parity import legacy


@unittest.skipUnless(current.native_advanced, "requires Rust advanced indicators")
class AdvancedParity(unittest.TestCase):
    def test_native_results_match_frozen_interpreter(self):
        old = importlib.import_module(legacy().__package__ + '.advanced_indicators')
        names = ('EXPMA DEMA TEMA TRIX PPO HMA KC SUPERTREND SAR KDJ KDJ_CANDLE STOCHRSI '
                 'MFI AO BIAS PVT BOP ADL CHO BBW BBP').split()
        params = [{}, dict(period=1, fast=1, slow=4, signal=2, smoothK=1, smoothD=3,
                           atrPeriod=2, rsiPeriod=3, multiplier=.61, stddev=1.25),
                  dict(period=7, fast=4, slow=13, signal=1, start=.01, increment=.07, maximum=.25)]
        native = current.native_advanced
        self.assertIsNotNone(native)
        for size in (0, 1, 2, 7, 33, 99):
            for flat in (False, True):
                bars = []
                for i in range(size):
                    c = 0.0 if flat or i < 3 else math.sin(i*.87)*13+i%3
                    spread = (i%4)*.37 if c else 0.0
                    bars.append(dict(close=c, open=c+.15*spread, high=c+spread, low=c-.7*spread, volume=i%5*19))
                for name in names:
                    for fields in params:
                        with self.subTest(size=size, flat=flat, name=name, fields=fields):
                            def run(*args):
                                result = native(*args)
                                self.assertIsNotNone(result)
                                return result
                            with patch.object(current, 'native_advanced', side_effect=run) as engine:
                                actual = current.calculate_advanced(bars, name, fields)
                            engine.assert_called_once()
                            expected = old.calculate_advanced(bars, name, fields)
                            self.assertEqual(json.dumps(actual), json.dumps(expected))

    def test_noncanonical_bars_retain_v1_semantics(self):
        old = importlib.import_module(legacy().__package__ + '.advanced_indicators')
        def outcome(module, bars, name, params):
            try:
                return json.dumps(module.calculate_advanced(bars, name, params))
            except (ArithmeticError, ValueError, TypeError, KeyError) as exc:
                return type(exc).__name__, str(exc)
        bar = dict(open=1.0, high=2.0, low=0.0, close=1.5, volume=1)
        for change in (dict(volume=2**70+1), dict(volume=None), dict(close=2), dict(open=None)):
            for name in ('BOP','MFI','ADL','EXPMA'):
                bars = [bar, {**bar, **change}, {**bar, 'close':3.0}]
                with self.subTest(change=change, name=name):
                    self.assertEqual(outcome(current,bars,name,{}),outcome(old,bars,name,{}))
