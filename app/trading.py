"""User-operated US trading. No agent entry point and no automatic trade retries."""
from __future__ import annotations

import json
import os
import re
import secrets
import sqlite3
import time
from collections import deque
from contextlib import contextmanager
from datetime import datetime
from decimal import Decimal, InvalidOperation
from pathlib import Path
from zoneinfo import ZoneInfo
from .broker_provider import BrokerRejected, BrokerUncertain, OPTION_SYMBOL, STOCK_SYMBOL, SYMBOL, TradeError, broker_config
from .option_tools import OptionToolsMixin
from .protection import ProtectionMixin, stop_config, stop_prices


try:
    from nasmarket_scan_native import TradeLog as _native_trade_log
except ImportError:
    _native_trade_log = None


try:
    from nasmarket_scan_native import trade_preview as _native_preview, trade_capacity as _native_capacity
except ImportError:
    _native_preview = _native_capacity = None


try:
    from nasmarket_scan_native import trade_commit as _native_commit, trade_reconcile as _native_reconcile
except ImportError:
    _native_commit = _native_reconcile = None


try:
    from nasmarket_scan_native import (trade_normalize as _native_normalize, trade_number as _native_number,
                                       trade_price as _native_price)
except ImportError:
    _native_normalize = _native_number = _native_price = None


ACTIVE = {'UNSUBMITTED', 'WAITING_SUBMIT', 'SUBMITTING', 'SUBMITTED', 'FILLED_PART',
          'CANCELLING_PART', 'CANCELLING_ALL', 'DISABLED'}
TYPES = {'NORMAL', 'MARKET', 'STOP', 'STOP_LIMIT', 'TRAILING_STOP', 'TRAILING_STOP_LIMIT'}
def number(value, name, positive=True):
    if _native_number is not None:
        return _native_number(value, name, positive)
    if isinstance(value, bool):
        raise TradeError(f'{name}须为有效数字')
    try:
        n = Decimal(str(value))
    except (InvalidOperation, ValueError):
        raise TradeError(f'{name}须为有效数字')
    if not n.is_finite() or abs(n) > 100000000 or (positive and n <= 0):
        raise TradeError(f'{name}超出允许范围')
    return n


def price(value, name='价格'):
    if _native_price is not None:
        return _native_price(value, name)
    n = number(value, name)
    step = Decimal('.01') if n >= 1 else Decimal('.0001')
    if n != n.quantize(step):
        raise TradeError(f'{name}精度不正确：1 美元及以上最多两位小数，否则最多四位')
    return float(n)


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
        if _native_normalize is not None and type(data) is dict:
            return _native_normalize(self, data)
        acc, env = str(data.get('acc_id', '')), data.get('env')
        self.account(acc, env)
        code = str(data.get('code', '')).upper()
        if not SYMBOL.fullmatch(code):
            raise TradeError('请输入有效的美股股票、ETF 或期权合约代码')
        side, kind = data.get('side'), data.get('order_type')
        if side not in {'BUY', 'SELL'} or kind not in TYPES:
            raise TradeError('不支持此买卖方向或订单类型')
        qty = number(data.get('qty'), '股数')
        if qty != int(qty) or qty > self.max_shares:
            raise TradeError(f'仅支持整股，单笔不超过 {self.max_shares} 股')
        session, tif = data.get('session', 'RTH'), data.get('time_in_force', 'DAY')
        if session not in {'RTH', 'ETH', 'OVERNIGHT', 'ALL'} or tif not in {'DAY', 'GTC'}:
            raise TradeError('交易时段或有效期不正确')
        if env == 'SIMULATE' and (kind not in {'NORMAL', 'MARKET'} or session != 'RTH' or tif != 'DAY'):
            raise TradeError('模拟交易第一版仅支持常规时段、当日有效的限价/市价单')
        if session != 'RTH' and kind != 'NORMAL':
            raise TradeError('盘前盘后及夜盘仅开放限价单；止损只开放常规时段')
        if kind not in {'NORMAL', 'MARKET'} and side != 'SELL':
            raise TradeError('第一版条件单仅用于卖出已有多头持仓')
        out = dict(acc_id=acc, env=env, code=code, side=side, order_type=kind, qty=int(qty),
                   session=session, time_in_force=tif, price=0)
        if data.get('close_position'):
            if side != 'SELL' or kind not in {'NORMAL', 'MARKET'}:
                raise TradeError('平仓仅支持卖出限价单或市价单')
            out['close_position'] = True
        q = self.quote(code)
        if q.get('code') != code or q.get('stock_type') not in {'STOCK', 'ETF', 'OPTION'}:
            raise TradeError('券商行情缺少匹配的证券代码或类型，无法确认交易标的')
        is_option = q.get('stock_type') == 'OPTION' or bool(OPTION_SYMBOL.fullmatch(code))
        multiplier = 1
        if is_option:
            if kind not in {'NORMAL','STOP','STOP_LIMIT'} or session != 'RTH' or tif != 'DAY':
                raise TradeError('期权仅开放 RTH / DAY 单腿限价及实盘多头止损')
            if q.get('stock_type') != 'OPTION' or not q.get('option_valid'):
                raise TradeError('无法确认期权合约信息')
            if q.get('option_standard_type') != 'STANDARD':
                raise TradeError('无法确认标准合约，暂不开放调整合约')
            # Fail closed for adjusted, index or unknown deliverables. No assumed x100.
            if any(number(q.get(k), '期权合约乘数') != 100 for k in
                   ('option_contract_size', 'option_contract_multiplier', 'lot_size')):
                raise TradeError('仅开放标准 100 股交割的股票/ETF 期权；合约乘数不匹配')
            if _option_expired(q.get('strike_time')):
                raise TradeError('期权合约已到期')
            multiplier = 100
            out.update(security_type='OPTION', multiplier=multiplier, option_type=q.get('option_type'),
                       expiry=q['strike_time'], strike_price=q.get('option_strike_price'), underlying=q.get('stock_owner'))
        current = float(number(q.get('last_price'), '行情价格'))
        if kind == 'MARKET':
            if q.get('market_state') != 'AFTERNOON':
                raise TradeError('当前不在美股常规交易时段，禁止提交市价单')
            age = quote_age_seconds(q.get('update_time'))
            if age < -2 or age > 5:
                raise TradeError('快照超过 5 秒，市价单暂不可用；请使用明确价格的限价单')
        # Validate security type even for manual limit orders. Snapshot age is shown in UI;
        # it is never represented as executable bid/ask.
        if kind in {'NORMAL', 'STOP_LIMIT', 'TRAILING_STOP_LIMIT'}:
            out['price'] = price(data.get('price')) if kind != 'TRAILING_STOP_LIMIT' else 0
        if kind in {'STOP', 'STOP_LIMIT'}:
            out['aux_price'] = price(data.get('aux_price'), '触发价')
            if out['aux_price'] >= current:
                raise TradeError('卖出止损触发价须低于最新快照价格')
            if kind == 'STOP_LIMIT' and out['price'] > out['aux_price']:
                raise TradeError('卖出止损限价不得高于触发价')
        if kind in {'TRAILING_STOP', 'TRAILING_STOP_LIMIT'}:
            out['trail_type'] = data.get('trail_type', 'PERCENTAGE')
            if out['trail_type'] not in {'PRICE', 'PERCENTAGE'}:
                raise TradeError('移动止损类型不正确')
            out['trail_value'] = float(number(data.get('trail_value'), '移动距离'))
            if out['trail_type'] == 'PERCENTAGE' and out['trail_value'] >= 100:
                raise TradeError('移动止损百分比必须小于 100')
            if out['trail_type'] == 'PERCENTAGE' and Decimal(str(out['trail_value'])) != Decimal(str(out['trail_value'])).quantize(Decimal('.01')):
                raise TradeError('移动止损百分比最多两位小数')
            if out['trail_type'] == 'PRICE' and out['trail_value'] >= current:
                raise TradeError('移动止损金额须低于当前价格')
            if out['trail_type'] == 'PRICE' and Decimal(str(out['trail_value'])) != Decimal(str(out['trail_value'])).quantize(Decimal('.0001')):
                raise TradeError('移动止损金额最多四位小数')
            if kind == 'TRAILING_STOP_LIMIT':
                out['trail_spread'] = price(data.get('trail_spread'), '限价偏移')
                if Decimal(str(out['trail_spread'])) != Decimal(str(out['trail_spread'])).quantize(Decimal('.001')):
                    raise TradeError('限价偏移最多三位小数')
        out['reference_price'] = out['price'] if kind == 'NORMAL' else current
        if is_option:
            for field in ('price','aux_price'):
                if field in out and Decimal(str(out[field])) != Decimal(str(out[field])).quantize(Decimal('.01')):
                    raise TradeError('美股期权价格最多两位小数')
        out['estimate'] = round(out['reference_price'] * out['qty'] * multiplier, 2)
        if out['estimate'] > self.max_notional:
            raise TradeError(f'单笔估算金额超过 ${self.max_notional:g} 上限')
        if data.get('protection') is not None:
            if env != 'REAL' or side != 'BUY' or kind not in {'NORMAL', 'MARKET'} or session != 'RTH' or tif != 'DAY':
                raise TradeError('成交后自动止损仅支持实盘、常规时段、当日有效的买入单')
            if q.get('market_state') != 'AFTERNOON':
                raise TradeError('请在美股常规交易时段提交带自动止损的买单')
            out['protection'] = stop_config(data['protection'])
            if is_option:
                out['protection']['option']=True
                tolerance=Decimal(str(out['protection']['tolerance']))
                if tolerance!=tolerance.quantize(Decimal('.01')):
                    raise TradeError('期权止损容限最多两位小数')
            trigger,_=stop_prices(out['reference_price'], out['protection'])
            if is_option and trigger>=min(current,out['reference_price']):
                raise TradeError('期权止损触发价须低于最新快照和买入限价')
        return out

    def check_capacity(self, order, existing=None):
        if _native_capacity is not None and type(order) is dict:
            return _native_capacity(self.broker, order, existing, number, ACTIVE, TradeError)
        acc, env = order['acc_id'], order['env']
        cap = self.broker.capacity(order, existing['order_id'] if existing else None)
        remaining = order['qty'] - (float(number(existing.get('dealt_qty'), '券商已成交数量', positive=False)) if existing else 0)
        if remaining <= 0:
            raise TradeError('订单数量须大于已成交数量')
        if order['side'] == 'BUY':
            if (order['qty'] if existing else remaining) > number(cap.get('max_cash_buy'), '券商现金购买能力', positive=False):
                raise TradeError('现金购买能力不足；第一版不启用融资买入')
        else:
            pos = next((p for p in self.broker.positions(acc, env) if p['code'] == order['code']), None)
            if not pos or number(pos.get('qty'), '券商持仓数量', positive=False) <= 0 or pos.get('position_side') == 'SHORT':
                raise TradeError('没有可卖出的多头持仓；第一版不允许做空')
            available = float(number(pos.get('can_sell_qty'), '券商可卖持仓', positive=False))
            if order.get('close_position'):
                if existing or float(pos['qty']) != order['qty']:
                    raise TradeError('持仓数量已变化或含碎股，请重新打开平仓面板')
                if available < float(pos['qty']):
                    raise TradeError('已有卖单或止损占用持仓，不能完整平仓；请先在订单中处理并确认撤单完成')
                pending_buys = [r for r in self.broker.orders(acc, env) if r.get('code') == order['code']
                                and r.get('trd_side') == 'BUY' and r.get('order_status') in ACTIVE]
                if pending_buys:
                    raise TradeError('该股仍有未结束的买单，可能继续增加持仓；请先撤销并确认买单结束')
            if existing:
                available += max(0, float(number(existing.get('qty'), '券商订单数量')) - float(number(existing.get('dealt_qty'), '券商已成交数量', positive=False)))
            if remaining > available or (order['qty'] if existing else remaining) > number(cap.get('max_position_sell'), '券商可卖数量', positive=False):
                raise TradeError('可卖数量不足，已有卖单/止损单可能占用了持仓；请先检查订单')

    def find_order(self, acc, env, order_id):
        rows = self.broker.orders(acc, env)
        order = next((r for r in rows if str(r['order_id']) == str(order_id)), None)
        if not order or not SYMBOL.fullmatch(str(order.get('code', ''))):
            raise TradeError('找不到该账号的美股订单')
        if order.get('order_status') not in ACTIVE:
            raise TradeError('订单已结束或状态不允许操作')
        return order

    def preview(self, owner, data):
        if _native_preview is not None and type(data) is dict:
            return _native_preview(self, owner, data, secrets.token_urlsafe, time.time, TradeError)
        kind = data.get('action', 'PLACE')
        if kind not in {'PLACE', 'MODIFY', 'CANCEL'}:
            raise TradeError('不支持的操作')
        acc, env = str(data.get('acc_id', '')), data.get('env')
        self.authorize(owner, acc, env)
        existing = None
        if kind == 'PLACE':
            order = self.normalize(data)
        else:
            existing = self.find_order(acc, env, data.get('order_id'))
            if kind == 'CANCEL':
                order = dict(acc_id=acc, env=env, order_id=str(existing['order_id']),
                             code=existing['code'], side=existing['trd_side'], qty=existing['qty'],
                             price=existing['price'], order_type=existing['order_type'])
            else:
                if existing['order_type'] not in {'NORMAL', 'STOP', 'STOP_LIMIT'}:
                    raise TradeError('第一版只支持限价及固定止损改单；其他类型请撤单后重设')
                session = existing.get('session')
                if session not in {'RTH', 'ETH', 'OVERNIGHT', 'ALL'}:
                    raise TradeError('无法确认原订单交易时段，请在券商客户端修改')
                order = self.normalize({**data, 'code': existing['code'], 'side': existing['trd_side'],
                    'order_type': existing['order_type'], 'session': session,
                    'time_in_force': existing.get('time_in_force', 'DAY')})
                order['order_id'] = str(existing['order_id'])
                if 'protection' in order:
                    raise TradeError('已有订单不能通过改单追加自动止损方案')
        if kind != 'CANCEL':
            self.check_capacity(order, existing)
        token = secrets.token_urlsafe(24)
        item = dict(owner=owner, expires=time.time() + 20, action=kind, order=order,
                    original=existing.copy() if existing is not None else None, preview_id=token)
        self.previews[token] = item
        return {k: v for k, v in item.items() if k not in {'owner', 'original'}}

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
        if _native_commit is not None and type(op_id) is str and type(owner) is str:
            return _native_commit(self, owner, preview_id, op_id, strategy_arm, time.time,
                                  TradeError, BrokerRejected, BrokerUncertain)
        if not re.fullmatch(r'[a-f0-9-]{32,36}', op_id):
            raise TradeError('操作编号无效')
        previous = self._previous_operation(op_id, owner)
        if previous:
            return previous
        preview = self.previews.get(preview_id)
        if not preview or preview['owner'] != owner or preview['expires'] <= time.time():
            raise TradeError('预览已过期，请重新核对订单')
        order, kind = preview['order'], preview['action']
        self.authorize(owner, order['acc_id'], order['env'])
        store = self._log_store() if type(owner) is str and type(op_id) is str else None
        def check_pending(payloads):
            blocked = False
            for raw in payloads:
                payload = json.loads(raw)
                if payload['acc_id'] == order['acc_id'] and payload['env'] == order['env']:
                    blocked = True
            if blocked:
                raise TradeError('此账号有结果待核对的操作，请先核对流水，避免重复下单')

        self._check_pending_operations(store, check_pending)
        existing = None
        if kind != 'PLACE':
            existing = self.find_order(order['acc_id'], order['env'], order['order_id'])
            old = preview['original']
            if any(existing.get(k) != old.get(k) for k in ('qty', 'price', 'aux_price', 'order_type', 'trd_side')):
                raise TradeError('订单已被修改，请重新预览')
        if kind != 'CANCEL':
            # Re-evaluate prices, symbol type and limits at the actual point of submission.
            self.quote_cache.pop(order['code'], None)
            checked = self.normalize(order)
            if order['order_type'] == 'MARKET' and abs(checked['reference_price'] / order['reference_price'] - 1) > .01:
                raise TradeError('市价参考价格变化超过 1%，请重新预览')
            order = {**order, **checked}
            self.check_capacity(order, existing)
        # Expiration and grants are checked again after all remote reads.
        self.authorize(owner, order['acc_id'], order['env'])
        if preview['expires'] <= time.time():
            raise TradeError('校验耗时较长，预览已过期，请重新预览')
        if strategy_arm is not None and (strategy_arm.get('cancelled') or strategy_arm['expires']<=time.time()):
            raise TradeError('策略授权已取消或到期，未提交')
        self.rate()
        if strategy_arm is not None and (strategy_arm.get('cancelled') or strategy_arm['expires']<=time.time()):
            raise TradeError('策略授权已取消或到期，未提交')
        payload, created = json.dumps(order), time.time()
        reserved = self._reserve_operation(store, owner, op_id, kind, order, payload, created, check_pending)
        if not reserved:
            return self._previous_operation(op_id, owner)
        self.previews.pop(preview_id, None)
        try:
            result = self.broker.place(order, 'NMT:' + op_id) if kind == 'PLACE' else self.broker.modify(order, kind == 'CANCEL')
            state = 'ACCEPTED'
        except BrokerRejected as exc:
            state, result = 'REJECTED', {'message': str(exc)}
        except BrokerUncertain as exc:
            state, result = 'UNKNOWN', {'message': f'券商未明确确认：{exc}。请核对券商订单，不会自动重发。'}
        except Exception:
            state, result = 'UNKNOWN', {'message': '连接异常，结果待核对。系统不会自动重发此操作。'}
        self._settle_operation(op_id, state, result)
        return self.operation(op_id)

    def reconcile(self, op_id):
        if _native_reconcile is not None and type(op_id) is str:
            return _native_reconcile(self, op_id, TradeError)
        op = self.operation(op_id)
        if not op:
            raise TradeError('找不到操作流水')
        order = op['payload']
        self.account(order['acc_id'], order['env'])
        rows = self.broker.orders(order['acc_id'], order['env'])
        match = None
        if op['kind'] == 'PLACE':
            match = next((r for r in rows if r.get('remark') == 'NMT:' + op_id), None)
        else:
            r = next((r for r in rows if str(r['order_id']) == order['order_id']), None)
            if r:
                if op['kind'] == 'CANCEL' and r.get('order_status') in {'CANCELLED_ALL', 'CANCELLED_PART', 'FILLED_ALL'}:
                    match = r
                if op['kind'] == 'MODIFY' and all(float(r.get(k) or 0) == float(order.get(k) or 0)
                        for k in ('qty', 'price', 'aux_price')):
                    match = r
        if match and op['state'] in {'UNKNOWN', 'SENDING'}:
            self._settle_operation(op_id, 'RECONCILED', [match])
        return self.operation(op_id)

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
