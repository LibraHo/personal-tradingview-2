"""Replay identical vendor responses through both production adapters."""
import importlib.util
import json
import os
import unittest
from collections import UserDict
from decimal import Decimal, localcontext
from pathlib import Path
from types import SimpleNamespace

from app import market_data, market_flow


def reference(module):
    directory = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not directory:
        raise unittest.SkipTest('requires frozen quote adapter')
    name = module.__name__.split('.')[-1]
    spec = importlib.util.spec_from_file_location('app._reference_' + name, Path(directory) / 'app' / (name + '.py'))
    legacy = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(legacy)
    return legacy


def records(rows):
    return 0, SimpleNamespace(to_dict=lambda orient: list(rows))


@unittest.skipUnless(all((market_data._native_bar, market_data._native_snapshots, market_data._native_chips,
                          market_flow.project_ticks, market_flow.option_volumes)), 'native quotes disabled')
class NativeQuoteReplay(unittest.TestCase):
    def compare(self, module, replay):
        def capture(target):
            try:
                # The serialized representation distinguishes ints, floats and signed zeros.
                return ('ok', json.dumps(replay(target), ensure_ascii=False, allow_nan=False))
            except (TypeError, ValueError, OverflowError, KeyError) as error:
                return (type(error).__name__, str(error))
        actual = capture(module)
        old = reference(module)
        expected = capture(old)
        self.assertEqual(expected, actual)
        return actual

    def test_histograms_and_bars(self):
        key = ('US.SPY', '5m', 'regular')
        base = dict(time=123, open='90', high=101, low=Decimal('90.20'), close=100,
                    volume=-0.0, turnover='bad', fields={'legacy': 2**59 + 1, 'flag': True})
        for levels in [[(95, 4), (94.99999, 2**59 + 1), (100, 2**59 + 3)],
                       [(95.0, 7), (95, 10), (100, 3)], [(2**55 + 1, 2**80), (1, 17)],
                       [], [[0, 1]], [[True, 1]], [['95', 4]], [(90, 0)]]:
            chip = dict(zip(('symbol', 'period', 'mode'), key), time=123, adjustment='qfq', levels=levels)
            with self.subTest(levels=levels):
                self.assertEqual(self.compare(market_data, lambda m: m.normalize_bar(
                    dict(base, chip_distribution=chip), key, 'qfq'))[0], 'ok')
        for change, exc in [({'time': 10**10}, 'ValueError'), ({'close': float('nan')}, 'ValueError'),
                            ({'fields': {'a' * 65: 1}}, 'ValueError'), ({'fields': {1: 5}}, 'TypeError'),
                            ({'volume': 10**450}, 'OverflowError')]:
            self.assertEqual(self.compare(market_data, lambda m: m.normalize_bar(dict(base, **change)))[0], exc)

    def test_custom_vendor_rows_levels_and_exact_chip_ranks(self):
        key = ('US.CUSTOM', '1d', 'regular')
        class ReversedPair(tuple):
            def __iter__(self):
                return reversed(self[:])
        class PriceLevels(list):
            def __iter__(self):
                return iter(self[::-1])
        class ExtraFields(UserDict):
            def items(self):
                return ([key, value] for key, value in self.data.items())
        huge = 1 << 210
        levels = PriceLevels([ReversedPair((huge, 94.99999)), (95, huge+1),
                              [2**54+3, huge*12], [2**54+2, huge*3], [95.0, 2]])
        distribution = dict(zip(('symbol','period','mode'), key), time=123, adjustment='qfq', levels=levels)
        row = UserDict(dict(time=123, open='95', high=100, low=94, close=100, fields=ExtraFields(
            {'custom':5,'unknown':float('nan'),'chip_winner_95':0}),chip_distribution=distribution))
        for precision in (3, 28):
            with self.subTest(precision=precision), localcontext() as ctx:
                ctx.prec=precision
                self.assertEqual(self.compare(market_data, lambda m:m.normalize_bar(row,key,'qfq'))[0], 'ok')
        for value in (1, {'levels':[]}, {**distribution,'time':0}, {**distribution,'levels':((100,20),)}):
            self.assertEqual(self.compare(market_data, lambda m:m.historical_chip_fields(value,key,'qfq',123,100)),
                             ('ok','{}'))
        class BadPair(tuple):
            def __iter__(self):
                return iter((2, 3, 4))
        bad={**distribution,'levels':[BadPair((1,2))]}
        self.assertEqual(self.compare(market_data,lambda m:m.historical_chip_fields(bad,key,'qfq',123,100))[0], 'ValueError')
        for value in (None, False, '0', -0.0, Decimal('1.125'), Decimal('-1.25'), 'NaN', 1 << 2048):
            self.compare(market_data, lambda m:[m.finite_number(value),m.optional_number(value)])

    def test_snapshots_and_failed_history(self):
        provider = SimpleNamespace(source_id='replay', adjustments=('none',))
        rows = [dict(symbol='US.SPY', name=0, price='5', pre_price='NaN',
                     after_change_percent=Decimal('-12.5'), overnight_change_percent=-0.0)] * 2
        provider.snapshots = lambda symbols: (iter(rows), True)
        def snapshots(m):
            return m.MarketData(provider, 'none', None).snapshots(['US.SPY'])
        self.assertEqual(self.compare(market_data, snapshots)[0], 'ok')
        rows.append(dict(symbol='US.INVALID'))
        self.assertEqual(self.compare(market_data, snapshots)[0], 'ValueError')
        row = dict(time=123, open=1, high=2, low=1, close=2)
        provider.fetch_bars = lambda *args: [row, dict(row, time=-1)]
        def history(m):
            def save(*args):
                self.fail('partial history saved')
            m.MarketData(provider, 'none', save).history(('US.SPY', '5m', 'regular'), 1)
        self.assertEqual(self.compare(market_data, history)[0], 'ValueError')

    def test_tickers(self):
        tick = dict(sequence=2**80 + 1, time='09:30:01.100', price='2.4', volume=10, ticker_direction='BUY')
        rows = [dict(tick, **change) for change in [{}, {'volume': 0}, {'price': 'NaN'},
                {'turnover': None}, {'turnover': float('inf')}, {'turnover': -0.0, 'type': None}]]
        ctx = SimpleNamespace(get_rt_ticker=lambda symbol, num: records(rows))
        self.assertEqual(self.compare(market_flow, lambda m: m.ticker_rows(ctx, 'US.SPY'))[0], 'ok')

    def test_options_batches_and_errors(self):
        chain = [dict(code=str(i), strike_price=i + 10, option_type='Call') for i in range(801)]
        chain.extend([dict(code='0', strike_price=11, option_type='pUt'),
                      dict(code='invalid', strike_price='NaN', option_type='PUT')])
        def replay(m, fail):
            batches, log = [], []
            def snapshots(codes):
                batches.append(codes)
                log.append('snapshot')
                if fail and len(batches) == 2:
                    return -1, 'quote unavailable'
                return records([dict(code=c, volume=(2**68 + 1 if c == '0' else 0)) for c in codes] +
                               [dict(code=codes[0], volume=Decimal('3.9')), dict(code='unknown', volume='bad')])
            ctx = SimpleNamespace(get_option_chain=lambda *args, **kw: records(chain), get_market_snapshot=snapshots)
            try:
                result = m.option_profile(ctx, 'US.SPY', '2026-11-09', lambda: log.append('limit'))
            finally:
                expected_lengths = [400, 400] if fail else [400, 400, 1]
                self.assertEqual([len(batch) for batch in batches], expected_lengths)
                self.assertEqual([c for batch in batches for c in batch], [str(i) for i in range(sum(expected_lengths))])
                self.assertEqual(log, ['limit'] + ['limit', 'snapshot'] * len(expected_lengths))
            return result
        self.assertEqual(self.compare(market_flow, lambda m: replay(m, False))[0], 'ok')
        self.assertEqual(self.compare(market_flow, lambda m: replay(m, True)), ('ValueError', 'quote unavailable'))
