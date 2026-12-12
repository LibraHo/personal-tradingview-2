"""Exact V1 JSON serialization through real Python and Rust indicator entry points."""
import importlib
import json
import math
import unittest
from unittest.mock import patch

from app import advanced_indicators as current
from test_order_preview_parity import legacy


class IndicatorCatalogParity(unittest.TestCase):
    def test_shared_defaults_preserve_field_order_and_number_types(self):
        from app import extra_indicators, msigm8, sixpulse
        reference = legacy().__package__
        for module in (current, extra_indicators, msigm8, sixpulse):
            name = module.__name__.split('.')[-1]
            old = importlib.import_module(reference + '.' + name)
            self.assertEqual(json.dumps(module.DEFAULTS), json.dumps(old.DEFAULTS), name)
        self.assertIs(current.DEFAULTS['SIXPULSE_SIGNAL'], sixpulse.DEFAULTS)
        self.assertIs(current.DEFAULTS['KDJ_CANDLE'], current.DEFAULTS['KDJ'])
        self.assertIs(current.DEFAULTS['MSIGM8'], msigm8.DEFAULTS)
        self.assertNotIn('adhesionBars', current.DEFAULTS['KDJ'])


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


class AverageParity(unittest.TestCase):
    def test_bbi_and_vwap_match_each_v1_interpreter(self):
        from app import indicators
        old = importlib.import_module(legacy().__package__ + '.indicators')
        if indicators._native_bbi is None:
            self.skipTest('requires native BBI and VWAP')
        def outcome(module, bars, name, p, reset):
            try:
                return json.dumps(module.calculate(bars,name,p,reset=reset))
            except (TypeError, ValueError, ArithmeticError) as exc:
                return type(exc).__name__, str(exc)
        for size in (0,1,8,75):
            for gap in (False,True):
                bars = []
                for i in range(size):
                    c = math.sin(i*.33)*16 if i%9 else 0.
                    bars.append(dict(high=c+2,low=c-1,close=c,volume=None if gap and i%11==3 else i%7,
                                     trade_date=str(i//12),session_date=None if i%10==0 else str(i//4)))
                for periods in ([3,6,12,24],[],[1,1,3.5],[2000],[2**65]):
                    self.assertEqual(outcome(indicators,bars,'BBI',{'periods':periods},'day'),
                                     outcome(old,bars,'BBI',{'periods':periods},'day'))
                for reset in ('day','session','never'):
                    self.assertEqual(outcome(indicators,bars,'VWAP',{},reset),outcome(old,bars,'VWAP',{},reset))
        bar = dict(high=3.0, low=1.0, close=2.0, volume=2**53)
        bars = [bar, {**bar,'volume':1}, {**bar,'volume':-(2**53)}]
        self.assertEqual(outcome(indicators,bars,'VWAP',{},'never'),outcome(old,bars,'VWAP',{},'never'))

class AdvancedScalarParity(unittest.TestCase):
    def setUp(self):
        self.old = importlib.import_module(legacy().__package__ + '.advanced_indicators')

    def compare(self, name, *args):
        def run(module):
            try:
                return repr(getattr(module, name)(*args))
            except Exception as error:
                return type(error).__name__, str(error)
        with self.subTest(name=name, args=repr(args)[:120]):
            self.assertEqual(run(self.old), run(current))

    def test_validations_and_scalar_types(self):
        from decimal import Decimal
        from fractions import Fraction
        for name, fields in current.DEFAULTS.items():
            for key in fields:
                for value in (True, 0, -1, .5, 1., 2000, float('inf'), float('nan'), 10**400, Decimal(2)):
                    self.compare('parameters', name, {key: value})
        for name in ('SIXPULSE_SIGNAL', 'SAR', 'EXPMA', 'unknown'):
            for args in (None, [], {'enabled':[]}, {'increment':1}, {'fast':15,'slow':13}):
                self.compare('parameters', name, args)
        with patch.object(current, 'smooth', return_value=None):
            for values in ([None, 1, -3, 0, None, 7], [2**92, 2**92-7, 0, -1],
                           [Decimal('1.2'), Decimal('2.4'), None, Decimal('3')],
                           [Fraction(2,7), Fraction(6,11), Fraction(9,4)],
                           [float('nan'), float('inf'), -0., 2.], [], [True, False, 3]):
                for n in (1, 2, 5, 0, -1, 2.5):
                    for fn in ('ema','rma','wma','rsi'):
                        self.compare(fn, values, n)
                    bars=[dict(high=v,low=v,close=v) for v in values]
                    self.compare('atr', bars, n)
                ds=list(reversed(values))
                self.compare('kdj_candle_signals', values, ds)
                self.compare('kdj_candle_signals', values, ds[:2])
        for line in ([0,2,3,0,1,-1,2]*4, [3.,2.,1.,4.,None]*5,
                     [Decimal('1.1'),Decimal('2.2'),Decimal('3.4')]*4,
                     [2**83,2**83+1,2**83-1]*4, [float('nan'),float('inf'),-0.]*4):
            rows=[dict(close=v,high=v,low=v) for v in line]
            for n in (1,2,5,2000):
                for data in (rows,tuple(rows),rows+[{}]):
                    for name in ('NINE','AROON'):
                        self.compare('calculate_advanced', data, name, {'period':n})

    def test_all_scalar_series_against_frozen_formulas(self):
        from decimal import Decimal
        from fractions import Fraction
        from collections import UserDict
        params = dict(period=3, fast=2, slow=4, rsiPeriod=3, signal=2,
                      smoothK=2, smoothD=1, atrPeriod=3)
        names = set(current.DEFAULTS) - {'MSIGM8','SIXPULSE','SIXPULSE_SIGNAL','NINE'}
        def outcome(module, bars, name):
            try:
                return repr(module.calculate_advanced(bars, name, params))
            except Exception as error:
                return type(error).__name__, str(error)
        with patch.object(current, 'native_advanced', None), patch.object(current, 'smooth', return_value=None):
            for prices in ([0,-3,4,7,0,4,4,1,-6,8], [2**95,-2**95,1,0,5]*3,
                           [Decimal('1.1'),Decimal('8.9'),Decimal('2.7'),Decimal('1.9')]*3,
                           [Fraction(31,7),Fraction(11,7),Fraction(0),Fraction(-10,11)]*3,
                           [float('inf'),float('nan'),-0.,7.2,-4.3,2.]*2,
                           [True,False,4,3,1,2]*2):
                rows = [dict(high=x+1, low=x-i%3, open=x, close=x, volume=i%5) for i,x in enumerate(prices)]
                for name in sorted(names):
                    for make in (lambda:rows, lambda:tuple(rows), lambda:iter(rows),
                                 lambda:[UserDict(v) for v in rows], lambda:[*rows,{}]):
                        with self.subTest(name=name, prices=repr(prices)[:50], container=make):
                            self.assertEqual(outcome(self.old, make(), name), outcome(current, make(), name))
