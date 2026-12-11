"""User-operated US trading. No agent entry point and no automatic trade retries."""
from __future__ import annotations

import json
import os
import secrets
import sqlite3
import time
from collections import deque
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo
from .broker_provider import BrokerRejected, BrokerUncertain, OPTION_SYMBOL, STOCK_SYMBOL, SYMBOL, TradeError, broker_config
from .option_tools import OptionToolsMixin
from .protection import ProtectionMixin, stop_config, stop_prices


from nasmarket_scan_native import (
    TradeLog as _native_trade_log,
    trade_capacity as _native_capacity,
    trade_commit as _native_commit,
    trade_normalize as _native_normalize,
    trade_number as number,
    trade_preview as _native_preview,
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


class TradeEngine(ProtectionMixin, OptionToolsMixin):
    """All methods run on one dedicated thread; SQLite is also a crash journal."""
    def __init__(self, path, broker=None, *, config=None):
        self.config = config or broker_config(broker)
        self.broker = self.config.trading_broker()
        self.path = str(path)
        Path(self.path).parent.mkdir(parents=True, exist_ok=True)
        self.grant = None
        self.previews = {}
        self.rates = deque()
        self.unlock_attempts = deque()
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

    def accounts(self):
        self.last_activity = time.time()
        stamp, rows = self.account_cache
        if time.time() - stamp > 15:
            rows = self.broker.accounts()
            if any(not isinstance(row.get('acc_id'), str) or not row['acc_id'].strip()
                   or row.get('trd_env') not in {'REAL', 'SIMULATE'} for row in rows):
                raise TradeError('券商账户缺少精确的账户编号或交易环境')
            self.account_cache = (time.time(), rows)
        return rows

    def account(self, acc, env):
        if env not in {'REAL', 'SIMULATE'}:
            raise TradeError('请选择有效的交易环境')
        match = next((r for r in self.accounts() if str(r['acc_id']) == str(acc)
                      and r['trd_env'] == env), None)
        if not match:
            raise TradeError('账号与交易环境不匹配，或账号没有美股权限')
        return match

    def unlock(self, owner, acc, password):
        self.account(acc, 'REAL')
        now = time.time()
        while self.unlock_attempts and now - self.unlock_attempts[0] > 60:
            self.unlock_attempts.popleft()
        if len(self.unlock_attempts) >= 3:
            raise TradeError('解锁尝试过多，请一分钟后再试')
        self.unlock_attempts.append(now)
        self.broker.unlock(password)
        self.grant = {'owner': owner, 'acc_id': str(acc), 'expires': time.time() + 900,
                      'generation': self.broker.generation}
        return {'expires': self.grant['expires']}

    def lock(self):
        self.pause_protections('交易已锁定，后续成交不会自动挂止损；请核对未成交买单并手动处理或解锁后恢复')
        had_grant = self.grant is not None
        self.grant = None
        self.previews.clear()
        if had_grant:
            self.broker.unlock(lock=True)
        return {'locked': True}

    def authorize(self, owner, acc, env):
        self.account(acc, env)
        if env == 'REAL':
            g = self.grant
            if not g or g['owner'] != owner or g['acc_id'] != str(acc) or g['expires'] <= time.time() \
                    or g['generation'] != self.broker.generation:
                raise TradeError('实盘已锁定，请先在本页面解锁此账号')

    def tick(self):
        if self.grant and self.grant['expires'] <= time.time():
            self.lock()
        self.previews = {k: v for k, v in self.previews.items() if v['expires'] > time.time()}
        self.protection_tick()
        if not self.grant and time.time() - self.last_activity > 120:
            self.broker.close()
            self.account_cache = (0, [])

    def state(self, owner):
        self.last_activity = time.time()
        g = self.grant
        return {'broker_provider': self.config.source_id, 'real_enabled': 'trading' in self.config.capabilities, 'unlock': {k:v for k,v in g.items() if k != 'owner'} if g and g['owner'] == owner else None,
                'max_notional': self.max_notional, 'max_shares': self.max_shares,
                'server_time': time.time()}

    def snapshot(self, acc, env):
        self.account(acc, env)
        return {'positions': self.broker.positions(acc, env), 'orders': self.broker.orders(acc, env),
                'funds': self.broker.funds(acc, env), 'as_of': time.time(),
                'protections': [{k:v for k,v in p.items() if k != 'owner'} for p in self.protections(acc, env)]}

    def quote(self, code):
        self.last_activity = time.time()
        stamp, q = self.quote_cache.get(code, (0, None))
        if time.time() - stamp > 3:
            q = self.broker.quote(code)
            self.quote_cache[code] = (time.time(), q)
        return q

    def option_chain(self, code, expiry=''):
        self.last_activity = time.time()
        key = (code, expiry)
        stamp, result = self.option_chain_cache.get(key, (0, None))
        if time.time()-stamp > 300:
            result = self.broker.option_chain(code, expiry)
            if len(self.option_chain_cache) >= 32:
                self.option_chain_cache.clear()
            self.option_chain_cache[key] = (time.time(), result)
        return result

    def normalize(self, data):
        return _native_normalize(self, data)

    def check_capacity(self, order, existing=None):
        return _native_capacity(self.broker, order, existing, number, ACTIVE, TradeError)

    def find_order(self, acc, env, order_id):
        rows = self.broker.orders(acc, env)
        order = next((r for r in rows if str(r['order_id']) == str(order_id)), None)
        if not order or not SYMBOL.fullmatch(str(order.get('code', ''))):
            raise TradeError('找不到该账号的美股订单')
        if order.get('order_status') not in ACTIVE:
            raise TradeError('订单已结束或状态不允许操作')
        return order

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

    def rate(self):
        now = time.monotonic()
        while self.rates and now - self.rates[0] >= 30:
            self.rates.popleft()
        if len(self.rates) >= 12:
            raise TradeError('操作过于频繁，请稍后再试；已为券商限频预留余量')
        if self.rates and now - self.rates[-1] < .05:
            time.sleep(.05)
        self.rates.append(time.monotonic())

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

    def acknowledge_unknown(self, op_id, confirmation):
        op = self.operation(op_id)
        if not op or op['state'] != 'UNKNOWN' or time.time() - op['created'] < 60:
            raise TradeError('请至少等待一分钟并先核对券商订单')
        if confirmation != f'已在券商核对 {op_id}' and not (
                self.config.source_id == 'opend' and confirmation == f'已在moomoo核对 {op_id}'):
            raise TradeError('请完整输入核对确认文字')
        self._settle_operation(op_id, 'MANUALLY_REVIEWED')
        return self.operation(op_id)

    def strategy_authorize(self, owner, acc, env):
        self.authorize(owner, acc, env)
        return {'expires': self.grant['expires'] if env == 'REAL' else time.time()+600}

    def strategy_execute(self, owner, config, side, signal, arm):
        from .strategy_execution import execute_strategy
        return execute_strategy(self, owner, config, side, signal, arm)

    def preferences(self, value=None):
        if value is not None:
            if not isinstance(value.get('quantities'), list) or not isinstance(value.get('stops'), list):
                raise TradeError('快捷设置格式不正确')
            quantities = [float(number(n, '快捷股数')) for n in value['quantities']]
            stops = [float(number(n, '止损比例')) for n in value['stops']]
            if not 1 <= len(quantities) <= 6 or not 1 <= len(stops) <= 5 or any(n != int(n) or n > self.max_shares for n in quantities) or any(n >= 100 for n in stops):
                raise TradeError('快捷数量或比例超出范围')
            templates = value.get('templates', [])
            if not isinstance(templates, list) or len(templates) > 8:
                raise TradeError('最多保存八个命名方案')
            validated = []
            for item in templates:
                config = stop_config(item)
                qty = number(item.get('qty'), '方案股数')
                if qty != int(qty) or qty > self.max_shares:
                    raise TradeError('方案股数须为允许范围内的整股')
                validated.append({**config, 'qty': int(qty)})
            option_quantities = value.get('option_quantities', self.preferences().get('option_quantities', [1, 2, 5]))
            if not isinstance(option_quantities, list) or not 1 <= len(option_quantities) <= 6:
                raise TradeError('期权快捷数量须为 1 至 6 个正整数')
            option_quantities = [float(number(n, '期权张数')) for n in option_quantities]
            if any(n != int(n) or n > min(self.max_shares, 100) for n in option_quantities):
                raise TradeError('期权快捷张数超出允许范围')
            value = dict(quantities=quantities, stops=stops, templates=validated, option_quantities=option_quantities)
        encoded = json.dumps(value) if value is not None else None
        if encoded is not None and len(encoded) > 12000:
            raise TradeError('快捷设置过大')
        store = self._log_store()
        if store is not None:
            row = store.presets(encoded)
        else:
            with self.db() as db:
                if encoded is not None:
                    db.execute('INSERT OR REPLACE INTO preferences VALUES (?,?)', ('presets', encoded))
                row = db.execute('SELECT value FROM preferences WHERE key=?', ('presets',)).fetchone()
        result = json.loads(row[0]) if row else {'quantities': [10, 50, 100], 'stops': [1, 2.5, 3]}
        result.setdefault('option_quantities', [1, 2, 5])
        result.setdefault('templates', [dict(name='开盘 10 股 · 2.5% 止损', qty=10, percent=2.5, mode='STOP', tolerance=0)])
        return result
