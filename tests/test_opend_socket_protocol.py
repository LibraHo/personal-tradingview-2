"""Exercise the real SDK constructors against a fragmented, loopback-only OpenD peer."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import nullcontext
from importlib.util import find_spec
import os
import socket
import subprocess
import sys
import threading
import time
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch


def exact(sock, size):
    chunks = bytearray()
    while len(chunks) < size:
        chunk = sock.recv(size - len(chunks))
        if not chunk:
            raise EOFError('fixture connection closed early')
        chunks.extend(chunk)
    return bytes(chunks)


def listener():
    sock = socket.socket()
    sock.bind(('127.0.0.1', 0))
    sock.listen()
    sock.settimeout(8)
    return sock


def eventually(predicate, timeout=6):
    deadline = time.monotonic() + timeout
    while not predicate():
        if time.monotonic() >= deadline:
            raise AssertionError('fixture timed out')
        time.sleep(.005)


def sdk_contexts():
    from moomoo import OpenQuoteContext, OpenSecTradeContext
    from moomoo.common import open_context_base as sdk, utils
    from moomoo.common.pb import InitConnect_pb2 as init, KeepAlive_pb2 as keep
    from moomoo.quote.quote_query import KeepAlive
    from app import opend_handshake
    from app.opend_connection import packet_context

    def run(factory, native):
        frames = []
        closed = threading.Event()
        cls = packet_context(factory) if native else factory

        def serve(server):
            for number in (71, 72):
                conn, _ = server.accept()
                with conn:
                    conn.settimeout(5)
                    for proto, schema in [(1001, init), (1004, keep)]:
                        header = exact(conn, 44)
                        assert header[:2] == b'FT' and int.from_bytes(header[2:6], 'little') == proto
                        request = schema.Request.FromString(exact(conn, int.from_bytes(header[12:16], 'little')))
                        frames.append((proto, request.SerializeToString()))
                        response = schema.Response(retType=0)
                        if proto == 1001:
                            body = response.s2c
                            body.serverVer, body.loginUserID, body.connID = 1000, 3, number
                            body.connAESKey, body.keepAliveInterval = 'fixture012345678', 30
                        else:
                            response.s2c.time = 4321
                        wire = utils.pack_pb_req(response, proto, 0, int.from_bytes(header[8:12], 'little'))[2]
                        for chunk in (wire[:1], wire[1:29], wire[29:45], wire[45:]):
                            conn.sendall(chunk)
                            time.sleep(.001)
                    if number == 72:
                        assert closed.wait(5)

        observations = []
        # Reduce only the reconnect timer delay. The actual disconnect/reconnect handlers run.
        real_timer = threading.Timer
        with listener() as server, ThreadPoolExecutor(1) as pool, \
             patch.object(sdk, 'Timer', side_effect=lambda delay, cb: real_timer(min(.02, delay), cb)), \
             patch.object(utils.SysConfig, 'get_proto_fmt', return_value=utils.ProtoFMT.Protobuf), \
             patch.object(utils.SysConfig, 'get_client_id', return_value='fixture'), \
             patch.object(utils.SysConfig, 'get_client_ver', return_value=100), \
             (patch.object(sdk.NetManager, 'default', side_effect=AssertionError('SDK socket manager called'))
              if native else nullcontext()), \
             (patch.object(sdk, 'CallbackExecutor', side_effect=AssertionError('SDK callback worker called'))
              if native else nullcontext()), \
             (patch.object(sdk, 'HandlerContext', side_effect=AssertionError('SDK callback registry called'))
              if native else nullcontext()), \
             (patch.object(factory, 'on_api_socket_reconnected', return_value=(0, ''))
              if factory is OpenSecTradeContext else nullcontext()):
            task = pool.submit(serve, server)
            kwargs = {'is_async_connect': True} if factory is OpenQuoteContext else {}
            with cls(host='127.0.0.1', port=server.getsockname()[1], is_encrypt=False, **kwargs) as context:
                for number in (71, 72):
                    eventually(lambda: context.get_sync_conn_id() == number and context.status == sdk.ContextStatus.READY)
                    observations.append((context.get_login_user_id(), context.status, context.get_sync_conn_id()))
                    codec = opend_handshake if native else KeepAlive
                    # Read a fixed fixture clock for the outgoing heartbeat only.
                    clock = SimpleNamespace(time=lambda: 1234)
                    with patch('moomoo.quote.quote_query.time', clock):
                        result = context._query_sync(codec.pack_keep if native else codec.pack_req,
                                                     codec.unpack_keep if native else codec.unpack_rsp, conn_id=number)
                    assert result == (0, '', 4321), result
                    observations.append(result)
            closed.set()
            task.result(timeout=5)
            eventually(lambda: context.status == sdk.ContextStatus.CLOSED)
        return frames, observations

    for factory in (OpenQuoteContext, OpenSecTradeContext):
        assert run(factory, False) == run(factory, True), factory.__name__


def socket_stream():
    from moomoo.common import network_manager as sdk
    from nasmarket_scan_native import OpenDSockets
    manager = OpenDSockets(sdk)
    stop = threading.Event()

    class Handler:
        def __init__(self):
            self.data = bytearray()
            self.closed = []
            self.tick = threading.Event()

        def on_connect(self, conn_id, info):
            info.notify_finish()

        def on_tick(self, conn_id, now):
            self.tick.set()

        def on_recv(self, conn_id, data):
            self.data.extend(data)

        def on_disconnect(self, conn_id, reason, msg):
            self.closed.append(reason)

    def poll():
        while not stop.is_set():
            manager.poll()

    # Closing a queued connection before the first poll must release its sync waiter.
    with listener() as server:
        cancelled = Handler()
        _, info = manager.connect(server.getsockname(), cancelled, 1, False, True)
        manager.close(info.conn_id, sdk.CloseReason.CloseNoNotify)
        manager.poll()
        assert info.event.is_set() and info.err == sdk.ConnectErr.CallClose and not cancelled.closed

    with ThreadPoolExecutor(3) as pool, listener() as server:
        poller = pool.submit(poll)
        try:
            calls = [Handler(), Handler()]
            infos = []
            for call in calls:
                _, info = manager.connect(server.getsockname(), call, 3, False, True)
                assert info.event.wait(3) and info.err == sdk.ConnectErr.Ok
                infos.append(info)
            peers = [server.accept()[0] for _ in calls]
            try:
                payloads = [bytes(range(256)) * 24576, b'other connection\x00']
                def exchange(peer, payload):
                    peer.settimeout(5)
                    assert exact(peer, len(payload)) == payload
                    peer.sendall(payload)
                    peer.shutdown(socket.SHUT_WR)
                for info, data in zip(infos, payloads):
                    for start in range(0, len(data), 128001):
                        assert manager.send(info.conn_id, data[start:start + 128001]) == (0, '')
                assert calls[1].tick.wait(3)
                exchanges = [pool.submit(exchange, peer, data) for peer, data in zip(peers, payloads)]
                for future in exchanges:
                    future.result(timeout=6)
                eventually(lambda: all(call.closed for call in calls))
                for handler, data in zip(calls, payloads):
                    assert handler.data == data and handler.closed == [sdk.CloseReason.RemoteClose]
            finally:
                for peer in peers:
                    peer.close()
            # A bound but non-listening loopback port deterministically refuses a connection.
            with socket.socket() as refused:
                refused.bind(('127.0.0.1', 0))
                _, info = manager.connect(refused.getsockname(), Handler(), 2, False, True)
                assert info.event.wait(3) and info.err == sdk.ConnectErr.Fail and info.msg == 'ECONNREFUSED'
        finally:
            stop.set()
            poller.result(timeout=2)


class SocketProtocol(unittest.TestCase):
    @unittest.skipUnless(find_spec('moomoo'), 'requires official SDK')
    def test_contexts_and_nonblocking_stream(self):
        process = subprocess.run([sys.executable, __file__, 'replay'], capture_output=True, text=True, timeout=45,
                                 env={**os.environ, 'PYTHONPATH': os.pathsep.join(sys.path)})
        self.assertEqual(process.returncode, 0, process.stderr)


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    silent = ModuleType('moomoo.common.ft_logger')
    silent.logger, silent.FTLog = Mock(), Mock()
    sys.modules[silent.__name__] = silent
    sdk_contexts()
    socket_stream()
