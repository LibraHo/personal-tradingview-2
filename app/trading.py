"""User-operated US trading. No agent entry point and no automatic trade retries."""
from __future__ import annotations

import json
import os
import secrets
import sqlite3
import time
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo
from .broker_provider import BrokerRejected, BrokerUncertain, OPTION_SYMBOL, STOCK_SYMBOL, SYMBOL, TradeError, broker_config
from .option_tools import OptionToolsMixin
from .protection import ProtectionMixin, stop_config, stop_prices


from nasmarket_scan_native import (
    BrokerAccess,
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


ACTIVE = {'UNSUBMITTED', 'WAITING_SUBMIT', 'SUBMITTING', 'SUBMITTED', 'FILLED_PART',
          'CANCELLING_PART', 'CANCELLING_ALL', 'DISABLED'}
TYPES = {'NORMAL', 'MARKET', 'STOP', 'STOP_LIMIT', 'TRAILING_STOP', 'TRAILING_STOP_LIMIT'}


def quote_age_seconds(timestamp):
    try:
        dt = datetime.fromisoformat(str(timestamp).replace('Z', '+00:00'))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=ZoneInfo('America/New_York'))
        return time.time() - dt.timestamp()
    except (ValueError, OverflowError, OSError):
        return float('inf')


def _option_expired(value):
    try:
        return datetime.strptime(value, '%Y-%m-%d').date() < datetime.now(ZoneInfo('America/New_York')).date()
    except (TypeError, ValueError):
        raise TradeError('无法确认期权到期日')


class TradeEngine(ProtectionMixin, OptionToolsMixin, BrokerAccess):
    """All methods run on one dedicated thread; SQLite is also a crash journal."""
    def __init__(self, path, broker=None, *, config=None):
        self.config = config or broker_config(broker)
        self.broker = self.config.trading_broker()
        self.path = str(path)
        Path(self.path).parent.mkdir(parents=True, exist_ok=True)
        self.grant = None
        self.previews = {}
        self.max_notional = float(os.getenv('TRADING_MAX_ORDER_USD', '10000'))
        self.max_shares = int(os.getenv('TRADING_MAX_SHARES', '1000'))
        self.last_activity = time.time()
        self.account_cache = (0, [])
        self.quote_cache = {}
        self.option_chain_cache = {}
        store = self._log_store(create=True)
        if store is None or type(self.config.source_id) is not str:
            self._initialize_log()
        else:
            store.initialize(self.config.source_id)
        self.init_protection()

    def _initialize_log(self):
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            legacy = db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='operations'").fetchone()
            db.execute('CREATE TABLE IF NOT EXISTS broker_identity (singleton INTEGER PRIMARY KEY CHECK(singleton=1), source TEXT NOT NULL)')
            identity = db.execute('SELECT source FROM broker_identity WHERE singleton=1').fetchone()
            if identity is None:
                if legacy and self.config.source_id != 'opend':
                    raise ValueError('旧交易数据库属于 OpenD，其他券商需要独立的数据库')
                db.execute('INSERT INTO broker_identity VALUES(1,?)', (self.config.source_id,))
            elif identity[0] != self.config.source_id:
                raise ValueError('交易数据库属于另一券商')
            db.execute('CREATE TABLE IF NOT EXISTS operations (id TEXT PRIMARY KEY, owner TEXT, '
                       'kind TEXT, payload TEXT, state TEXT, result TEXT, created REAL)')
            db.execute('CREATE TABLE IF NOT EXISTS preferences (key TEXT PRIMARY KEY, value TEXT)')
            db.execute("UPDATE operations SET state='UNKNOWN' WHERE state='SENDING'")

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

    def normalize(self, data):
        return _native_normalize(self, data)

    def check_capacity(self, order, existing=None):
        return _native_capacity(self.broker, order, existing, number, ACTIVE, TradeError)

    def preview(self, owner, data):
        return _native_preview(self, owner, data, secrets.token_urlsafe, time.time, TradeError)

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

    def operation(self, op_id):
        reader = self._log_store() if type(op_id) is str else None
        if reader is not None:
            return reader.operation(op_id)
        with self.db() as db:
            row = db.execute('SELECT * FROM operations WHERE id=?', (op_id,)).fetchone()
        if not row:
            return None
        return {**dict(row), 'payload': json.loads(row['payload']),
                'result': json.loads(row['result']) if row['result'] else None}

    def journal(self, acc, env):
        self.account(acc, env)
        default_operation = type(self).operation is TradeEngine.operation and 'operation' not in vars(self)
        reader = self._log_store() if type(env) is str and default_operation else None
        if reader is not None:
            return reader.journal(str(acc), env)
        with self.db() as db:
            rows = db.execute("SELECT id FROM operations ORDER BY (state IN ('UNKNOWN','SENDING')) DESC, created DESC LIMIT 100").fetchall()
        return [r for x in rows if (r := self.operation(x['id']))['payload']['acc_id'] == str(acc)
                and r['payload']['env'] == env]

    def _previous_operation(self, op_id, owner):
        previous = self.operation(op_id)
        if previous and previous['owner'] != owner:
            raise TradeError('此操作属于另一登录会话')
        return previous

    def _settle_operation(self, op_id, state, result=None):
        store = self._log_store() if type(op_id) is str else None
        payload = json.dumps(result) if state != 'MANUALLY_REVIEWED' else None
        if store is not None:
            store.settle(op_id, state, payload)
            return
        with self.db() as db:
            if payload is None:
                db.execute("UPDATE operations SET state=? WHERE id=? AND state='UNKNOWN'", (state, op_id))
            else:
                db.execute("UPDATE operations SET state=?,result=? WHERE id=? AND state IN ('SENDING','UNKNOWN')",
                           (state, payload, op_id))

    _pending_sql = "SELECT payload FROM operations WHERE state IN ('UNKNOWN','SENDING')"

    def _check_pending_operations(self, store, check_pending):
        if store is None:
            with self.db() as db:
                check_pending(row[0] for row in db.execute(self._pending_sql))
        else:
            check_pending(store.pending())

    def _reserve_operation(self, store, owner, op_id, kind, order, payload, created, check_pending):
        default_protection = all(name not in vars(self) and getattr(type(self), name) is getattr(ProtectionMixin, name)
                                 for name in ('create_protection', 'save_protection'))
        if store is not None and default_protection:
            plan = self.protection_record(op_id, owner, order)
            reserved = store.reserve(op_id, owner, kind, payload, created, check_pending,
                                     json.dumps(plan) if plan is not None else None)
        else:
            with self.db() as db:
                db.execute('BEGIN IMMEDIATE')
                reserved = db.execute('SELECT 1 FROM operations WHERE id=?', (op_id,)).fetchone() is None
                if reserved:
                    check_pending(row[0] for row in db.execute(self._pending_sql))
                    db.execute('INSERT INTO operations (id,owner,kind,payload,state,result,created) VALUES (?,?,?,?,?,?,?)',
                               (op_id, owner, kind, payload, 'SENDING', None, created))
                    self.create_protection(op_id, owner, order, db)
        return reserved

    def commit(self, owner, preview_id, op_id, strategy_arm=None):
        return _native_commit(self, owner, preview_id, op_id, strategy_arm, time.time,
                              TradeError, BrokerRejected, BrokerUncertain)

    def reconcile(self, op_id):
        return _native_reconcile(self, op_id, TradeError)

    def strategy_execute(self, owner, config, side, signal, arm):
        from .strategy_execution import execute_strategy
        return execute_strategy(self, owner, config, side, signal, arm)

    def preferences(self, value=None):
        return _native_presets(self, value)

    def _preset_row(self, encoded):
        with self.db() as db:
            if encoded is not None:
                db.execute('INSERT OR REPLACE INTO preferences VALUES (?,?)', ('presets', encoded))
            return db.execute('SELECT value FROM preferences WHERE key=?', ('presets',)).fetchone()
