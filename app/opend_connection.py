"""Connect an asynchronous SDK quote context through the Rust readiness loop."""
import time

from nasmarket_scan_native import opend_connect_quote


def connect_quote_context(factory, timeout=None, **kwargs):
    return opend_connect_quote(lambda: factory(is_async_connect=True, **kwargs), timeout, time)
