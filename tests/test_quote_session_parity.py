"""Replay quote cooldowns, group quotas and connection readiness against frozen V1."""
import importlib.util
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from app import opend_connection, opend_market


def reference(name):
    root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires frozen V1')
    spec = importlib.util.spec_from_file_location('app._v1_' + name, Path(root, 'app', name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Clock:
    def __init__(self):
        self.now = 1000.0
        self.delays = []

    def monotonic(self):
        return self.now

    time = monotonic

    def sleep(self, seconds):
        self.delays.append(seconds)
        self.now += seconds


def result(fn, *args):
    try:
        return fn(*args)
    except Exception as exc:
        return type(exc).__name__, str(exc)


class QuoteSessions(unittest.TestCase):
    def test_permission_expiry_and_request_clock(self):
        def run(module):
            clock = Clock()
            with patch.object(module, 'time', clock):
                bridge = module.OpenDMarket(None, {})
                observed = []
                for symbol in ('SH.600000', 'SZ.000001', 'US.BRK.B', 'HK.00700', ''):
                    for message in ('NO QUOTE RIGHT', '无权限测试', 'Permission denied', '其它错误'):
                        observed.append(result(bridge.raise_quote_error, symbol, message))
                        observed.append(dict(bridge.permission_errors))
                        for delta in (0, 299, 1):
                            clock.now += delta
                            observed.append(result(bridge.check_permission, symbol))
                for delta in (0, .125, .52, 2.0):
                    clock.now += delta
                    bridge.rate_limit()
                    observed.append(bridge.last_request)
                return observed, clock.delays
        self.assertEqual(run(reference('opend_market')), run(opend_market))

    def test_group_order_failures_and_quota(self):
        def rows(values):
            return SimpleNamespace(to_dict=lambda key: values)

        def run(module, failure):
            clock = Clock()
            fake = SimpleNamespace(UserSecurityGroupType=SimpleNamespace(ALL='ALL'), RET_OK=0)
            with patch.dict(sys.modules, moomoo=fake), patch.object(module, 'time', clock):
                bridge = module.OpenDMarket(None, {})
                ctx = Mock()
                bridge.ensure = lambda: ctx
                ctx.get_user_security_group.return_value = (1, 'unavailable') if failure == 1 else (0, rows([
                    {'group_type': k, 'group_name': n} for k, n in [
                        ('SYSTEM', 'index'), ('CUSTOM', '沪深'), ('SYSTEM', 'Favorites'), ('CUSTOM', '沪深')]]))
                ctx.get_user_security.side_effect = lambda name: (2, 'blocked') if failure == 2 and name == 'Favorites' else (
                    0, rows([{'code': code} for code in ('US.SPY', 'SH.600001', 'US.SPY')]))
                value = result(bridge.watchlists)
                return value, ctx.mock_calls, clock.delays, bridge.last_request, bridge.last_activity
        prior = reference('opend_market')
        for failure in range(3):
            self.assertEqual(run(prior, failure), run(opend_market, failure))

    def test_subscription_health_and_connection_reset(self):
        def run(module, fail):
            bridge = module.OpenDMarket(None, {})
            key = ('US.SPY', '5m', 'all')
            bridge.ctx = ctx = Mock()
            if fail:
                ctx.close.side_effect = OSError('disconnected')
            observed = []
            for active, wrong_basis in ((False, False), (True, False), (True, True)):
                if active:
                    bridge.active[key] = 1
                if wrong_basis:
                    bridge.basis_errors.add(key)
                observed.append((bridge.is_subscribed(key), bridge.stream_healthy(key)))
            bridge.live_sessions[('US.SPY', 'K_5M')] = 'all'
            bridge.reset(RuntimeError('feed error'))
            return (observed, bridge.active, bridge.live_sessions, bridge.basis_errors,
                    bridge.ctx, bridge.last_error, ctx.mock_calls)
        prior = reference('opend_market')
        for fail in (True, False):
            self.assertEqual(run(prior, fail), run(opend_market, fail))

    def test_ready_timeout_and_cleanup(self):
        def run(module, timeout, ready, close_error):
            clock = Clock()
            calls = []
            class Context:
                def get_sync_conn_id(self):
                    calls.append('query')
                    return 19 if len(calls) == ready else 0
                def close(self):
                    calls.append('close')
                    if close_error:
                        raise RuntimeError('close failed')
            context = Context()
            with patch.object(module, 'time', clock), patch.dict(os.environ, OPEND_CONNECT_TIMEOUT_SECONDS='-1'):
                value = result(module.connect_quote_context, lambda **kw: context, timeout)
            return value is context or value, calls, clock.delays
        prior = reference('opend_connection')
        for timeout in (0, .2, None):
            for ready in (1, 3, 30):
                for fail in (True, False):
                    self.assertEqual(run(prior, timeout, ready, fail), run(opend_connection, timeout, ready, fail))
