"""Connect SDK context callbacks to the shared Rust OpenD socket reactor."""
import atexit
import threading
import time
from functools import lru_cache

from nasmarket_scan_native import OpenDLifecycle, OpenDSockets, OpenDTransport, opend_context_start, opend_connect_quote, opend_handshake_ready, opend_query, opend_receive


_manager_lock = threading.Lock()
_manager = None


def _poll_sockets(manager, stopped):
    while not stopped.is_set():
        manager.poll()


def _socket_manager():
    global _manager
    with _manager_lock:
        if _manager is None:
            from moomoo.common import network_manager
            manager = OpenDSockets(network_manager)
            stopped = threading.Event()
            worker = threading.Thread(target=_poll_sockets, args=(manager, stopped),
                                      name="opend-sockets", daemon=True)
            worker.start()

            def shutdown():
                stopped.set()
                worker.join()

            atexit.register(shutdown)
            _manager = manager
        return _manager


@lru_cache(maxsize=2)
def _receiver_class(factory):
    from moomoo.common import open_context_base
    from . import opend_handshake as handshake

    class NativeBase(open_context_base.OpenContextBase):
        def __init__(self, host, port, is_encrypt=None, is_async_connect=False, ai_type=0):
            opend_context_start(self, open_context_base, _socket_manager, host, port,
                                is_encrypt, is_async_connect, ai_type)

        def close(self, reason=open_context_base.CloseReason.Close):
            return OpenDLifecycle.close(self, open_context_base, reason)

        def _connect_sync(self):
            return OpenDLifecycle.connect(self, open_context_base)

        def _init_connect_sync(self):
            return OpenDLifecycle.initialize(self, open_context_base)

        def on_connect(self, conn_id, conn_info):
            return OpenDLifecycle.connected(self, open_context_base, conn_info)

        def on_disconnect(self, conn_id, reason, msg):
            return OpenDLifecycle.disconnected(self, open_context_base, reason, msg)

        def _wait_reconnect(self, wait_reconnect_interval=6):
            return OpenDLifecycle.schedule(self, open_context_base, wait_reconnect_interval)

        def _reconnect(self):
            return OpenDLifecycle.reconnect(self, open_context_base)

    class Context(factory, NativeBase):
        def _send_init_connect_sync(self):
            config = open_context_base.SysConfig
            ret, msg, reply = self._query_sync(
                handshake.pack_init, handshake.unpack_init,
                client_ver=int(config.get_client_ver()), client_id=str(config.get_client_id()),
                recv_notify=True, is_encrypt=self.is_encrypt(), push_proto_fmt=config.get_proto_fmt(),
                ai_type=self._ai_type,
            )
            if ret == open_context_base.RET_OK:
                self._handle_init_connect_rsp(reply)
            return ret, msg

        def _handle_init_connect_rsp(self, data):
            with self._lock:
                return opend_handshake_ready(self, open_context_base, data)

        def keep_alive(self):
            return self._query_async(handshake.pack_keep, handshake.unpack_keep, conn_id=self._opend_conn_id)

        def _get_sync_query_processor(self, pack_func, unpack_func):
            def query(**kwargs):
                return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'connected')
            return query

        def _query_sync(self, pack_func, unpack_func, **kwargs):
            return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'sync')

        def _query_async(self, pack_func, unpack_func, **kwargs):
            return opend_query(self, open_context_base, pack_func, unpack_func, kwargs, 'async')

        def on_recv(self, conn_id, data):
            with self._lock:
                OpenDTransport.receive(self, open_context_base, conn_id, data)

        def on_tick(self, conn_id, now):
            with self._lock:
                OpenDTransport.tick(self, open_context_base, now)

        def _check_req_timeout(self):
            OpenDTransport.expire(self, open_context_base)

        def _pop_all_req_info(self, err):
            with self._lock:
                OpenDTransport.disconnect(self, err)

        def can_send_proto(self, proto_id):
            with self._lock:
                return OpenDTransport.can_send(self, open_context_base, proto_id)

        def _handle_recv(self):
            opend_receive(self, open_context_base)

    # The SDK uses the class name in market authorization errors.
    Context.__name__ = factory.__name__
    return Context


def packet_context(factory):
    if isinstance(factory, type) and (factory.__module__, factory.__name__) in {
        ('moomoo.quote.open_quote_context', 'OpenQuoteContext'),
        ('moomoo.trade.open_trade_context', 'OpenSecTradeContext'),
    }:
        return _receiver_class(factory)
    return factory


def connect_quote_context(factory, timeout=None, **kwargs):
    return opend_connect_quote(lambda: packet_context(factory)(is_async_connect=True, **kwargs), timeout, time)
