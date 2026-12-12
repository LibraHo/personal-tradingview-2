"""Replay SDK request registration, dispatch and completion without a network manager."""
from datetime import datetime, timedelta
from importlib.util import find_spec
import os
import subprocess
import sys
from threading import RLock
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch


def replay():
    logger_module = ModuleType('moomoo.common.ft_logger')
    logger_module.logger, logger_module.FTLog = Mock(), Mock()
    sys.modules[logger_module.__name__] = logger_module
    from moomoo import OpenQuoteContext, OpenSecTradeContext
    from moomoo.common import open_context_base as sdk
    from app.opend_connection import packet_context

    def run(cls, mode, case):
        events, pending, clock = [], {}, [datetime(2024, 1, 1)]
        lock = RLock()
        ctx = SimpleNamespace(_lock=lock, _conn_id=7, _req_map=pending, _status='READY',
                              _sync_query_connect_timeout=.04, conn_str=lambda:'fixture')
        if case in ('connect', 'closed', 'timeout', 'connect_unlimited'):
            ctx._status = 'CLOSED' if case == 'closed' else 'START'
        if case == 'connect_unlimited':
            ctx._sync_query_connect_timeout = None

        def event(name, *args):
            events.append((name, lock._is_owned(), *args))

        def sleep(seconds):
            event('sleep', seconds)
            assert events.count(('sleep', False, .02)) < 4
            clock[0] += timedelta(seconds=seconds)
            if case.startswith('connect'):
                ctx._status = 'READY'

        def can_send(proto):
            event('ready', proto)
            return ctx._status == 'READY'

        def pack(**arguments):
            event('pack', tuple(arguments.items()))
            if case == 'pack_fails':
                raise ValueError('bad input')
            if case == 'interrupt':
                raise KeyboardInterrupt('stop')
            if case == 'pack_none':
                return None
            if case == 'pack_long':
                return range(6)
            if case == 'pack_short':
                return ()
            if case == 'pack_error':
                return -9, {'error': 'pack'}, None, None, None
            return iter((0, '', b'fixture', 1004, 29))

        def request(**args):
            event('register', tuple(args.items()))
            if case == 'request_ctor':
                raise ValueError('registration failed')
            req = SimpleNamespace(**args, err=sdk.PacketErr.Ok, rsp=None, msg='')

            def wait():
                event('wait')
                if case == 'wait_exception':
                    raise RuntimeError('wait failed')
            req.wait = wait
            return req

        def send(conn, wire):
            key = sdk.ProtoInfo(1004, 29)
            req = pending[key]
            event('send', conn, wire, req.is_sync, req.unpack_func is unpack)
            if case == 'send_reentrant_error':
                del pending[key]
                return -8, 'already removed'
            if case == 'send_error':
                return -7, ['rejected']
            if case == 'send_raises':
                raise OSError('send failed')
            if case == 'send_none':
                return None
            if case == 'send_short':
                return iter(())
            if case == 'send_long':
                return range(3)
            if case == 'deferred' or not req.is_sync:
                return 0, ''
            pending.pop(key)
            if case in ('packet_err', 'empty_err'):
                req.err = sdk.PacketErr.Invalid
                req.msg = '' if case == 'empty_err' else {'error':'decoded'}
            else:
                req.rsp = b'reply'
            return 0, ''

        def unpack(rsp):
            event('unpack', rsp)
            if case == 'unpack_exception':
                raise ValueError('bad reply')
            if case == 'unpack_none':
                return None
            if case == 'unpack_short':
                return [0, '']
            if case == 'unpack_long':
                return range(4)
            if case == 'unpack_error':
                return -5, 'wire error', [19]
            return iter((0, '', rsp))

        ctx.can_send_proto = can_send
        ctx._net_mgr = SimpleNamespace(send=send)
        with patch.multiple(sdk, ReqInfo=request, time=SimpleNamespace(time=lambda:100.),
                            datetime=SimpleNamespace(now=lambda:clock[0]), sleep=sleep,
                            logger=SimpleNamespace(info=lambda m:event('log',m))):
            try:
                if mode == 'sync':
                    result = cls._query_sync(ctx, pack, unpack, probe=42)
                elif mode == 'async':
                    result = cls._query_async(ctx, pack, unpack, probe=42)
                else:
                    result = cls._get_sync_query_processor(ctx, pack, unpack)(probe=42)
            except BaseException as exc:
                result = ('exception', type(exc).__name__, str(exc))
        assert sum(e[0] == 'send' for e in events) <= 1
        return result, events, sorted(pending)

    count = 0
    for factory in (OpenQuoteContext, OpenSecTradeContext):
        cls = packet_context(factory)
        for mode in ('sync', 'async', 'connected'):
            for case in ('ok', 'pack_fails', 'interrupt', 'pack_none', 'pack_long', 'pack_short',
                         'pack_error', 'connect', 'closed', 'timeout', 'connect_unlimited',
                         'request_ctor', 'send_reentrant_error', 'send_error', 'send_raises',
                         'send_none', 'send_short', 'send_long', 'deferred', 'packet_err',
                         'empty_err', 'wait_exception', 'unpack_exception', 'unpack_none',
                         'unpack_short', 'unpack_long', 'unpack_error'):
                expected = run(factory, mode, case)
                actual = run(cls, mode, case)
                assert actual == expected, (factory.__name__, mode, case, actual, expected)
                count += 1
    return count


class QueryProtocol(unittest.TestCase):
    @unittest.skipUnless(find_spec('moomoo'), 'requires official SDK')
    def test_queries_match_sdk(self):
        result = subprocess.run([sys.executable, __file__, 'replay'],
                                env={**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)},
                                capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('162 cases', result.stdout)


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    print(replay(), 'cases')
