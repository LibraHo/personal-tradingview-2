"""User-operated US trading. No agent entry point and no automatic trade retries."""
from __future__ import annotations

import sqlite3
from contextlib import contextmanager
from pathlib import Path
from .broker_provider import BrokerRejected, BrokerUncertain, OPTION_SYMBOL, STOCK_SYMBOL, SYMBOL, TradeError, broker_config
from .protection import ProtectionMixin, stop_config, stop_prices


from nasmarket_scan_native import (
    ACTIVE_ORDERS as ACTIVE, ORDER_TYPES as TYPES, BrokerAccess,
    quote_age_seconds, option_expired as _option_expired,
    TradeLog as _native_trade_log,
    trade_capacity as _native_capacity,
    trade_commit as _native_commit,
    trade_normalize as _native_normalize,
    trade_number as number,
    trade_preview as _native_preview,
    trade_presets as _native_presets,
    trade_price as price,
    trade_reconcile as _native_reconcile,
)


class TradeEngine(BrokerAccess):
    """All methods run on one dedicated thread; SQLite is also a crash journal."""
    def __init__(self, path, broker=None, *, config=None):
        self.config = config or broker_config(broker)
        self.broker = self.config.trading_broker()
        self.path = str(path)
        Path(self.path).parent.mkdir(parents=True, exist_ok=True)
        self.initialize_broker()

    @contextmanager
    def db(self):
        conn = sqlite3.connect(self.path, timeout=5)
        conn.row_factory = sqlite3.Row
        conn.execute('PRAGMA journal_mode=WAL')
        try:
            with conn:
                yield conn
        finally:
            conn.close()

    def _log_store(self, *, create=False):
        if _native_trade_log is None or 'db' in vars(self) or type(self).db is not TradeEngine.db:
            return None
        if not self.path or self.path == ':memory:' or self.path.startswith('file:'):
            return None
        if not Path(self.path).is_file() and not (create and not Path(self.path).exists()):
            return None
        if any((t, sqlite3.PrepareProtocol) in sqlite3.adapters for t in (str, float, type(None))):
            return None
        from .native_cache import database_error
        try:
            return _native_trade_log(self.path, database_error)
        except (ImportError, OSError):
            return None
