"""Compare socket lifecycle events to the pinned SDK using an in-memory context."""
from contextlib import contextmanager
import importlib.util
import os
import subprocess
import sys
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

    def run(cls, state, operation, variant):
        log, requests = [], {}
        depth = 0

        @contextmanager
        def locked():
            nonlocal depth
            depth += 1
            try:
                yield
            finally:
                depth -= 1

        def record(*fields):
            log.append((depth, *fields))

        def keep_alive():
            record('keepalive')
            if variant == 4:
                raise RuntimeError('fixture heartbeat')
            return (0, '') if variant % 2 == 0 else (-1, 'busy')

        ctx = SimpleNamespace(
            _lock=locked(), _status=state, _conn_id=3, _recv_buf=bytearray(b'old'),
            _req_map=requests, _conn_alive_timeout=20., _query_timeout=5.,
            _last_recv_time=0., _last_keep_alive_time=0., _keep_alive_interval=6.,
            conn_str=lambda: 'fixture', keep_alive=keep_alive,
            close=lambda **kw: record('close', kw['reason'].name),
        )
        ctx._handle_recv = lambda: record('parse', bytes(ctx._recv_buf))
        ctx._check_req_timeout = lambda: cls._check_req_timeout(ctx)

        def finish(req):
            record('notify', req.serial_no, req.err.name, req.msg, tuple(requests))
            if variant == 3:
                raise RuntimeError('fixture completion')
            if variant == 4:
                requests.pop(req.serial_no)

        for serial, start in enumerate([5., 5.01, 4., 2.]):
            req = SimpleNamespace(proto_id=1000, serial_no=serial, req_time=start,
                                  is_sync=serial % 2 == 0, err=sdk.PacketErr.Ok, msg='')
            req.notify_finish = lambda req=req: finish(req)
            requests[serial] = req
        original = list(requests.values())
        with patch.object(sdk, 'time', SimpleNamespace(time=lambda: 10.)), \
             patch.object(sdk, 'logger', SimpleNamespace(warning=lambda m: record('warning', m))):
            try:
                if operation == 'receive':
                    cls.on_recv(ctx, variant, b'bytes')
                elif operation == 'tick':
                    cls.on_tick(ctx, 7, [5.99, 6., 19.99, 20., 12.][variant])
                elif operation == 'expire':
                    cls._check_req_timeout(ctx)
                elif operation == 'disconnect':
                    cls._pop_all_req_info(ctx, sdk.PacketErr.Timeout)
                else:
                    proto = [0, sdk.ProtoId.InitConnect, sdk.ProtoId.KeepAlive, None, -1][variant]
                    record('permission', cls.can_send_proto(ctx, proto))
            except Exception as exc:
                record('exception', type(exc).__name__, str(exc))
        return (log, depth, bytes(ctx._recv_buf), ctx._last_keep_alive_time,
                tuple(requests), [(q.err.name, q.msg) for q in original])

    count = 0
    for factory in (OpenQuoteContext, OpenSecTradeContext):
        cls = packet_context(factory)
        for state in ('START', 'CONNECTING', 'CONNECTED', 'READY', 'CLOSING', 'CLOSED', 'WAIT_RECONNECT'):
            for operation in ('receive', 'tick', 'expire', 'disconnect', 'permission'):
                for variant in range(5):
                    expected = run(factory, state, operation, variant)
                    actual = run(cls, state, operation, variant)
                    assert actual == expected, (factory.__name__, state, operation, variant, actual, expected)
                    count += 1
    return count


class TransportProtocol(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'), 'requires official SDK')
    def test_transport_matches_sdk(self):
        result = subprocess.run([sys.executable, __file__, 'replay'],
                                env={**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)},
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('350 cases', result.stdout)


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    print(replay(), 'cases')
