"""Bind the SDK socket and context lock to the Rust OpenD transport."""
import time
from functools import lru_cache

from nasmarket_scan_native import OpenDTransport, opend_connect_quote, opend_query, opend_receive


@lru_cache(maxsize=2)
def _receiver_class(factory):
    from moomoo.common import open_context_base

    class Context(factory):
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
