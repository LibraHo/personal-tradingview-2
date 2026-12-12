"""Replay OpenD subscription cancellation, cached hour corrections and idle shutdown."""
import importlib
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from app import opend_market
from test_order_preview_parity import legacy


class LiveSessionParity(unittest.TestCase):
    def test_hour_corrections_and_lifecycle_order(self):
        old = importlib.import_module(legacy().__package__ + '.opend_market')

        def run(module):
            trace = []
            clock = [100.]
            failures = set()
            def record(name):
                def call(*args):
                    trace.append((name, args))
                    if name in failures:
                        raise RuntimeError(name)
                return call

            class Lock:
                def __init__(self, name):
                    self.name = name
                def __enter__(self):
                    trace.append(('enter', self.name))
                def __exit__(self, kind, error, tb):
                    trace.append(('exit', self.name, type(error).__name__))

            time = SimpleNamespace(monotonic=lambda:clock[0])
            with patch.object(module, 'time', time):
                bridge = module.OpenDMarket(None, {})
                bridge.lock, bridge.hours_lock = Lock('sdk'), Lock('hours')
                bridge.depth_feed = SimpleNamespace(cleanup=record('depth cleanup'), close=record('depth close'))
                bridge.ticker_feed = SimpleNamespace(cleanup=record('ticker cleanup'), close=record('ticker close'))
                bridge.subscribe = record('subscribe')
                bridge.fetch_bars = record('history')
                bridge.unsubscribe_unused = record('release')
                key = ('US.SPY', '120m', 'regular')
                def capture(method, *args):
                    try:
                        trace.append(method(*args))
                    except Exception as error:
                        trace.append((type(error).__name__, str(error)))
                def bars(start, end):
                    return [dict(time=1793716200+i*3600, open=i, high=i+3, low=i-1, close=i+1,
                                 volume=10+i, turnover=20+i) for i in range(start,end)]
                for rows in (bars(0,17), bars(4,9), bars(0,3)):
                    trace.append(bridge.remember_hours(key, rows))
                trace.append(bridge.live_rows(key,bars(13,18)))
                plain = bars(1,2)
                trace.append(bridge.live_rows(('SH.X','120m','regular'),plain) is plain)
                for failure in ('history','subscribe'):
                    failures.add(failure)
                    capture(bridge.subscribe_bars,key,'qfq',record('push'))
                    failures.clear()
                    trace.append(bool(bridge.sinks))
                capture(bridge.subscribe_bars,key,'none',record('push'))
                cancel = bridge.subscribe_bars(key,'qfq',record('push'))
                trace.append(key in bridge.sinks)
                cancel()
                cancel()
                trace.append((bool(bridge.sinks),bool(bridge.native_hours)))
                bridge.permission_errors.update(US={'message':'x'},CN={'message':'y'})
                bridge.retry('SH.X')
                trace.append(dict(bridge.permission_errors))
                bridge.ctx = SimpleNamespace(close=record('ctx close'))
                for clock[0] in (115.,115.01):
                    bridge.cleanup()
                    trace.append(bridge.ctx is None)
                bridge.ctx = SimpleNamespace(close=record('ctx close'))
                bridge.active[key]=5
                bridge.sinks[key]=record('push')
                bridge.close_if_idle()
                failures.add('ctx close')
                capture(bridge.close)
                trace.append((bridge.ctx is None,bool(bridge.active),bool(bridge.sinks)))
                failures.clear()
                bridge.close()
                trace.append((bridge.ctx is None,bool(bridge.active),bool(bridge.sinks)))
            return trace

        self.assertEqual(run(opend_market),run(old))
