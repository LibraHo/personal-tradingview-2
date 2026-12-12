"""Offline OpenD 3007 callback replay with the real SDK message classes."""
import importlib.util
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_market


def replay(benchmark=False):
    logger = ModuleType('moomoo.common.ft_logger')
    logger.logger = logger.FTLog = Mock()
    sys.modules[logger.__name__] = logger
    import pandas as pd
    from moomoo import KLType
    from moomoo.common.pb import Qot_UpdateKL_pb2 as pb

    prior = opend_market
    if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
        spec = importlib.util.spec_from_file_location('app._push_reference', Path(root) / 'app/opend_market.py')
        prior = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(prior)

    sample = dict(time='2026-11-01 01:30:00', isBlank=False, openPrice=14, highPrice=20,
                  lowPrice=5, closePrice=12, volume=2**54+7, turnover=120, pe=3.15,
                  turnoverRate=-5, lastClosePrice=11, timestamp=2.4)
    def update(market=11, code='BRK.B', kind='K_5M', basis=1, rows=None, name=None):
        msg = pb.Response(retType=0)
        msg.s2c.security.market, msg.s2c.security.code = market, code
        msg.s2c.rehabType = basis
        msg.s2c.klType = kind if isinstance(kind, int) else KLType.to_number(kind)[1]
        if name is not None:
            msg.s2c.name = name
        for record in [sample] if rows is None else rows:
            bar = msg.s2c.klList.add()
            for key, value in record.items():
                setattr(bar, key, value)
        return msg

    def connect(module, native):
        calls = []
        def on_error(key, value):
            calls.append(('error', key, value))
        bridge = module.OpenDMarket(None, {}, on_error)
        for symbol in ('US.BRK.B', 'SH.600000', 'SZ.000001'):
            for period in ('5m','15m','60m','120m','240m','1d','1w','1mo'):
                key = (symbol, period, 'regular')
                bridge.active[key] = 1
                bridge.sinks[key] = lambda bars, k=key: calls.append(('bars', k, bars))
        with patch.object(module, 'connect_quote_context') as factory:
            bridge.ensure()
            handler = factory.return_value.set_handler.call_args.args[0]
        if native:
            bridge._receive_update = Mock(wraps=bridge._receive_update)
        def run(message):
            calls.clear()
            try:
                ret, frame = handler.on_recv_rsp(message)
            except Exception as exc:
                ret, frame = type(exc).__name__, str(exc)
            return ret, frame, (list(calls), bridge.basis_errors.copy(), bridge.last_error)
        return bridge, run

    cases = []
    for market, code in [(11,'BRK.B'), (21,'600000'), (22,'000001'), (99, 'XX')]:
        for kind in ['K_1M','K_5M','K_60M','K_120M','K_240M','K_DAY','K_WEEK','K_MON','K_10M',999]:
            cases.extend(update(market, code, kind, basis) for basis in (0,2,1))
    rows = [sample, dict(time='2026-03-08 02:15:00', isBlank=True),
            dict(sample, hpVolume=1.5, volume=1000, turnover=-1), dict(sample, hpVolume=float('nan'))]
    cases.extend([update(rows=rows, name=''), update(rows=[], basis=0), update(name='中文'),
                  update(rows=[dict(sample, highPrice=float('inf'))]), update(rows=[dict(sample, time='bad')]),
                  update(rows=[dict(sample, time='bad')], basis=2), update(rows=[dict(sample, time='2026-1-2 9:3:7')]),
                  update(rows=[dict(sample, time='1970-01-01 00:00:00')], market=21),
                  pb.Response(), pb.Response(retType=0), pb.Response(retType=-12,retMsg='permission denied')])
    _, old = connect(prior, False)
    new_bridge, new = connect(opend_market, True)
    class SDKMessage:
        DESCRIPTOR = None
        def __init__(self, message):
            self.message = message
        def __getattr__(self, name):
            return getattr(self.message, name)

    def reference(message):
        return old(SDKMessage(message) if prior is opend_market else message)
    for index, message in enumerate(cases):
        a, b, c = reference(message)
        x, y, z = new(message)
        assert a == x and c == z, (index, a, x, c, z)
        if isinstance(b, pd.DataFrame):
            pd.testing.assert_frame_equal(b, y, check_exact=True)
        else:
            assert b == y, (index, b, y)
    assert new_bridge._receive_update.call_count == len(cases)
    _, frame, (events, _, _) = new(update(rows=rows))
    assert len(frame) == 4 and events[0][1] == ('US.BRK.B','5m','regular')
    assert events[0][2][1]['open'] == 0 and events[0][2][1]['volume'] == 0
    assert events[0][2][2]['volume'] == 1.5 and events[0][2][2]['turnover'] is None
    _, _, (events, _, _) = new(update(kind='K_60M'))
    assert [event[1][1] for event in events] == ['60m','120m','240m']
    if benchmark:
        new_bridge._receive_update = new_bridge._receive_update._mock_wraps
        for size in (1,64):
            message = update(rows=[sample]*size)
            old_times, new_times = [], []
            for r in range(40):
                for func, times in ((reference,old_times),(new,new_times))[::1 if r%2 else -1]:
                    start = time.perf_counter()
                    func(message)
                    times.append((time.perf_counter()-start)*1000)
            print(size, 'bars push median ms', statistics.median(old_times), statistics.median(new_times))
    return len(cases)


class PushProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo') and opend_market.opend_kline_update, 'requires official SDK and Rust decoder')
    def test_full_callback_against_official_sdk(self):
        env = {**os.environ, 'PYTHONPATH':os.pathsep.join(sys.path)}
        proc = subprocess.run([sys.executable, __file__, 'replay'], env=env, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn('131 push replays', proc.stdout)


if __name__ == '__main__' and 'replay' in sys.argv:
    print(replay('bench' in sys.argv), 'push replays')
