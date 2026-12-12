import hashlib
import importlib.util
import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from app import opend_market


def reference_module():
    if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
        spec = importlib.util.spec_from_file_location('app._opend_reference', Path(root)/'app/opend_market.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module
    return None


def replay(module, failure):
    calls, snapshots, listeners = [], [], {}
    clock = [100.]
    sdk = SimpleNamespace(Session=SimpleNamespace(NONE='NONE', ALL='ALL', RTH='RTH', ETH='ETH'), RET_OK=0,
                          SubType=SimpleNamespace(**{v:v for v in module.PERIODS.values()}))
    reply = {'sub':(0, ''), 'unsub':(0, '')}

    def subscribe(symbol, channel, *, session, subscribe_push):
        calls.append(('sub', symbol, channel, session, subscribe_push))
        return reply['sub']

    def unsubscribe(symbol, channel):
        calls.append(('unsub', symbol, channel))
        return reply['unsub']

    bridge = module.OpenDMarket(None, listeners)
    ctx = SimpleNamespace(subscribe=subscribe, unsubscribe=unsubscribe, close=lambda:calls.append(('close',)))
    def ensure():
        bridge.ctx = ctx
        return ctx
    bridge.ensure = ensure
    bridge.rate_limit = lambda:calls.append(('rate',))
    bridge.last_activity = clock[0]
    regular = ('US.A', '60m', 'regular')
    extended = ('US.A', '120m', 'extended')
    all_hours = ('US.A', '240m', 'all')
    cn = ('SH.B', '240m', 'regular')
    daily = ('SH.B', '1d', 'regular')

    def step(action, *args):
        try:
            outcome = action(*args)
        except Exception as exc:
            outcome = (type(exc).__name__, str(exc))
        snapshots.append((outcome, list(bridge.active.items()), list(bridge.live_sessions.items()),
                          bridge.last_activity, bridge.last_error, bridge.ctx is not None,
                          dict(bridge.permission_errors)))

    with patch.dict(sys.modules, {'moomoo':sdk}), patch.object(module, 'MAX_STREAMS', 5), \
         patch('time.monotonic', side_effect=lambda:clock[0]), patch('time.time', return_value=900.):
        step(bridge.subscribe, regular)
        clock[0] += 1
        if failure == 'permission':
            reply['sub'] = (1, 'No quote right')
        elif failure == 'connection':
            reply['sub'] = (1, 'reset stream')
        step(bridge.subscribe, extended)
        step(bridge.subscribe, regular)
        bridge.retry('US.A')
        reply['sub'] = (0, '')
        for key in (extended, all_hours, regular, cn, daily, ('US.C', '1m', 'regular')):
            step(bridge.subscribe, key)
        listeners[extended] = [1]
        for now in (164.999, 165., 165.999, 166.):
            clock[0] = now
            step(bridge.unsubscribe_unused)
        listeners.clear()
        if failure == 'unsubscribe':
            reply['unsub'] = (2, 'bad unsubscribe')
        step(bridge.unsubscribe_unused)
        step(bridge.subscribe, regular)
    return calls, snapshots


class NativeOpenDStreamTests(unittest.TestCase):
    def test_session_upgrades_aliases_capacity_and_recovery(self):
        reference = reference_module()
        for failure in ('none','permission','connection','unsubscribe'):
            with self.subTest(failure=failure):
                result = replay(opend_market, failure)
                if reference:
                    self.assertEqual(result, replay(reference, failure))
                frozen = {
                    'none': '2b3c6d12e1424c4877c8c201cae9c898f6408d3a40d2096061e69d1446b593b8',
                    'permission': 'acf8fcb997d4b6819f4c3522be481f64ad94b24a882787ef195d1c01ebe1f916',
                    'connection': 'ff4c673889839c2961aba3d4245204798ed3fa828bcbe81aa15fb25269a1a313',
                    'unsubscribe': '3a8e912c59590e4edb0b608709e542e2179f4e021707e4029064215b2286a24d',
                }
                self.assertEqual(hashlib.sha256(repr(result).encode()).hexdigest(), frozen[failure])
                if failure == 'none':
                    calls = result[0]
                    self.assertEqual([call[3] for call in calls if call[0]=='sub'], ['RTH','ETH','ALL','NONE','RTH'])
                    self.assertEqual([call[2] for call in calls if call[0]=='unsub'], [['K_DAY'],['K_60M']])

    def test_all_kline_channels_and_pushes(self):
        reference = reference_module()
        for symbol in ('US.A','SH.B','SZ.C','HK.D'):
            for period in opend_market.PERIODS:
                source = opend_market.PERIODS[period]
                if period in ('120m', '240m') and symbol.startswith('US.'):
                    source = 'K_60M'
                elif period == '240m' and symbol.startswith(('SH.', 'SZ.')):
                    source = 'K_DAY'
                if reference:
                    self.assertEqual(source, reference.opend_kline(symbol, period))
                self.assertEqual(opend_market.opend_kline(symbol, period), source)
                for push, kind in opend_market.PERIODS.items():
                    self.assertEqual(opend_market.push_matches((symbol,period,'regular'),symbol,push), kind==source)
        with self.assertRaises(KeyError):
            opend_market.opend_kline('US.A','1y')
