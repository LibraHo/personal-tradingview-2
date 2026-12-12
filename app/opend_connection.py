"""Connect an asynchronous SDK quote context through the Rust readiness loop."""
import time
from functools import lru_cache

from nasmarket_scan_native import opend_connect_quote, opend_receive


@lru_cache(maxsize=2)
def _receiver_class(factory):
    from moomoo.common import open_context_base

    class Context(factory):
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
