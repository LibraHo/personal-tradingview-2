"""Persistent plans, broker fills and account position snapshots for the trading journal."""
import json
import re
import sqlite3
import sys
import uuid
from contextlib import contextmanager
from datetime import date, datetime, timezone
from typing import Annotated, Any, Literal

from fastapi import HTTPException, Query
from nasmarket_scan_native import (
    ledger_resolve_fill as resolve_fill_id, ledger_reference_ids as reference_ids,
    ledger_plan_record as plan_record, ledger_snapshot_plan as snapshot_plan,
    ledger_fill_data as fill_data, ledger_write_fill, ledger_fill_view,
    ledger_broker_source as broker_source, ledger_candidate_pair as candidate_pair,
    ledger_condition, ledger_condition_ids, ledger_levels, ledger_quantity,
    ledger_embedded_book, ledger_embedded_plan, ledger_embedded_delete, ledger_embedded_link,
    LedgerRequests, ledger_embedded_positions, ledger_import_positions, ledger_ingest_broker,
    ledger_embedded_review, ledger_embedded_reconcile,
    ledger_new_fill, ledger_embedded_manual, ledger_receipt, ledger_remember,
    ledger_schema, ledger_validate_symbol as validate_symbol, ledger_check_instrument,
    ledger_digest, ledger_snapshot_fingerprint, ledger_reconcile_fields,
    ledger_manual_fields, ledger_trade_fields, ledger_plan_fields as plan_fields, ledger_snapshot_rows,
    ledger_book as _native_book, ledger_read_record,
    ledger_save_plan as _native_save_plan, ledger_delete_plan as _native_delete_plan,
    ledger_manual_fill as _native_manual_fill, ledger_link_fill as _native_link_fill,
    ledger_group_review as _native_group_review, ledger_reconcile as _native_reconcile, ledger_archive as _native_archive,
)
from pydantic import AwareDatetime, BaseModel, ConfigDict, Field, StringConstraints, model_validator


_host = sys.modules[__name__]


def storage_path(db, path):
    if (path and str(path) != ':memory:' and not str(path).startswith('file:')
            and type(db) is sqlite3.Connection and not db.in_transaction and db.row_factory is sqlite3.Row
            and db.text_factory is str and not any((t, sqlite3.PrepareProtocol) in sqlite3.adapters
                                                   for t in (str, int, float, bool))):
        return path
    return None


def native_book(path, market, **query):
    from .native_cache import database_error
    result = _native_book(path, market, database_error, **query)
    return json.loads(result) if result is not None else None


def read_record(db, path, market, ident, kind, **query):
    from .native_cache import database_error
    return ledger_read_record(_host, db, path, market, ident, kind, database_error, **query)


Market = Literal['CN', 'US']
Side = Literal['BUY', 'SELL', 'SELL_SHORT', 'BUY_BACK']
Key = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=128)]
Text = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=2000)]
Positive = Annotated[float, Field(gt=0, allow_inf_nan=False)]
Finite = Annotated[float, Field(allow_inf_nan=False)]
SYMBOL = {'CN': r'(?:SH|SZ|BJ)\.[0-9]{6}', 'US': r'US\.[A-Z][A-Z0-9.\-]{0,15}'}
OPTION = re.compile(r'(US\.[A-Z][A-Z0-9.\-]*?)(\d{6})([CP])(\d{1,10})')


def fail(detail, status=422):
    raise HTTPException(status, detail)


def stamp(value):
    return value.astimezone(timezone.utc).isoformat(timespec='microseconds')


def now():
    return stamp(datetime.now(timezone.utc))


def dump(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False)


def canonical_json(raw):
    return dump(json.loads(raw))


def digest(value):
    return ledger_digest(value, _host)


class Input(BaseModel):
    model_config = ConfigDict(extra='forbid', str_strip_whitespace=True, allow_inf_nan=False)


PlanPeriod = Literal['1m', '5m', '15m', '30m', '60m', '120m', '240m', '1d', '1w', '1mo']
Note = Annotated[str, StringConstraints(max_length=5000)]


class PlanCondition(Input):
    id: Key
    source: Literal['SIXPULSE', 'BOLL', 'SMA', 'EMA', 'BBI', 'VWAP', 'MACD', 'RSI', 'PRICE', 'TREND', 'CHANLUN']
    period: PlanPeriod
    signal: Literal['reds', 'greens', 'above', 'below', 'bullish', 'bearish', 'B1', 'B2', 'B2S', 'B3', 'S1', 'S2', 'S2S', 'S3', 'B1_LOCKED', 'B2_LOCKED', 'B2S_LOCKED', 'B3_LOCKED', 'S1_LOCKED', 'S2_LOCKED', 'S2S_LOCKED', 'S3_LOCKED', 'DIV_TOP_LOCKED', 'DIV_BOTTOM_LOCKED', 'TREND_TOP_LOCKED', 'TREND_BOTTOM_LOCKED', 'RANGE_TOP_LOCKED', 'RANGE_BOTTOM_LOCKED']
    line: Literal['main', 'upper', 'mid', 'lower'] = 'main'
    threshold: float = Field(default=6, ge=0, allow_inf_nan=False)
    params: dict[str, Any] = Field(default_factory=dict, max_length=24)
    confirmation: Literal['close', 'live'] = 'close'

    @model_validator(mode='after')
    def valid_indicator_condition(self):
        return ledger_condition(self)


class PlanConditions(Input):
    join: Literal['all', 'any'] = 'all'
    items: list[PlanCondition] = Field(default_factory=list, max_length=12)


class DefenseReference(Input):
    condition: PlanCondition | None = None
    period: PlanPeriod
    label: Annotated[str, StringConstraints(min_length=1, max_length=160)]


class PlanRisk(Input):
    defense_reference: DefenseReference | None = None
    entry_price: Positive | None = None
    qty: Positive | None = None
    budget: Positive | None = None
    max_position_percent: float | None = Field(default=None, gt=0, le=100)
    defense_source: Annotated[str, StringConstraints(max_length=200)] = '手动填写'
    note: Note = ''


class PlanLevels(Input):
    previous_high: Positive | None = None
    previous_low: Positive | None = None
    platform_high: Positive | None = None
    platform_low: Positive | None = None
    gap_up: Positive | None = None
    gap_down: Positive | None = None
    take_profit: Positive | None = None

    @model_validator(mode='after')
    def ordered_ranges(self):
        return ledger_levels(self)


class PlanReference(Input):
    label: Annotated[str, StringConstraints(min_length=1, max_length=160)]
    price: Positive
    period: PlanPeriod
    bar_time: int = Field(ge=0)


class PlanDetails(Input):
    tracking_period: PlanPeriod | None = None
    strategy: Literal['indicator', 'limit_up', 'news', 'other'] = 'indicator'
    structure_mode: Literal['manual', 'auto'] = 'manual'
    version: Literal[1] = 1
    title: Annotated[str, StringConstraints(max_length=100)] = ''
    entry: PlanConditions = Field(default_factory=PlanConditions)
    exit: PlanConditions = Field(default_factory=PlanConditions)
    entry_note: Note = ''
    exit_note: Note = ''
    notes: Note = ''
    risk: PlanRisk = Field(default_factory=PlanRisk)
    levels: PlanLevels = Field(default_factory=PlanLevels)
    mode: Literal['regular', 'extended', 'all'] = 'regular'
    references: list[PlanReference] = Field(default_factory=list, max_length=30)
    author: Literal['manual', 'agent'] = 'manual'

    @model_validator(mode='after')
    def unique_condition_ids(self):
        return ledger_condition_ids(self)


class Plan(Input):
    symbol: Key
    period: PlanPeriod
    side: Literal['BUY', 'SELL']
    trigger: Text
    size: Annotated[str, StringConstraints(max_length=2000)] = ''
    stop: Positive | None = None
    status: Literal['draft', 'active', 'closed', 'skipped'] = 'active'
    details: PlanDetails | None = None


class NewPlan(Plan):
    request_id: Key


class PlanReflection(Input):
    why: Text
    outcome: Text
    next_step: Text


class UpdatePlan(Plan):
    reflection: PlanReflection | None = None

    @model_validator(mode='after')
    def closed_review(self):
        if self.reflection and self.status != 'closed':
            raise ValueError('执行完成后才能复盘')
        return self

    revision: int = Field(ge=1)
    request_id: Key | None = None


class Instrument(Input):
    symbol: Key
    code: Key
    kind: Literal['stock', 'option']
    expiry: date | None = None
    strike: Positive | None = None
    right: Literal['C', 'P'] | None = None

    def check(self, market):
        return ledger_check_instrument(self, market)


class Trade(Instrument):
    at: AwareDatetime
    side: Side
    qty: Positive
    price: Positive

    @model_validator(mode='after')
    def contract_quantity(self):
        return ledger_quantity(self, False)


class Fill(Trade):
    account: Key
    broker_id: Key | None = None
    request_id: Key
    manual_confirm: bool = False
    plan_id: str | None = Field(default=None, max_length=32)
    source: Literal['manual', 'screenshot'] = 'manual'


class BrokerFill(Trade):
    broker_id: Key
    broker_status: Literal['OK', 'CHANGED'] = 'OK'


class Cancelled(Input):
    broker_id: Key


class Position(Instrument):
    qty: Finite
    cost: Finite | None = None

    @model_validator(mode='after')
    def contract_quantity(self):
        return ledger_quantity(self, True)


class Snapshot(Input):
    account: Key
    as_of: AwareDatetime
    complete: bool
    rows: list[Position] = Field(max_length=5000)
    source: Literal['manual', 'screenshot'] = 'screenshot'


class TradeReview(Input):
    revision: int = Field(ge=1)
    plan_id: str | None = Field(default=None, max_length=32)
    execution: Text
    quality: Text
    note: str = Field(default='', max_length=5000)
    group_ids: list[Key] = Field(default_factory=list, max_length=100)
    group_revisions: dict[Key, int] = Field(default_factory=dict, max_length=100)


class Reconcile(Input):
    manual_id: Key
    broker_fill_id: Key

    @model_validator(mode='before')
    @classmethod
    def legacy_field(cls, value):
        return ledger_reconcile_fields(value)


class PlanFillLink(Input):
    revision: int = Field(ge=1)


# The Python SQLite adapter executes each statement individually to preserve outer transactions.
DDL = tuple(ledger_schema())


def schema(db):
    if db.execute("SELECT 1 FROM sqlite_master WHERE type='index' AND name='plan_fill_runs_symbol'").fetchone():
        return
    # Execute statements separately: executescript implicitly commits an enclosing transaction.
    for sql in DDL:
        db.execute(sql)


@contextmanager
def transaction(connect_db, write=False):
    with connect_db() as db:
        schema(db)
        db.execute('BEGIN IMMEDIATE' if write else 'BEGIN')
        yield db


def reference_exists(db, market, kind, ident):
    return bool(reference_ids(db, market, kind, ident))


def request_record(db, market, kind, key, value):
    return ledger_receipt(_host, db, market, kind, key, value)


def remember(db, market, kind, key, value, ident):
    ledger_remember(_host, db, market, kind, key, value, ident)


def write_fill(db, fill):
    ledger_write_fill(db, fill, dump)


def trade_fields(raw):
    return ledger_trade_fields(raw, _host)


def new_fill(db, market, account, fields, source, broker_id, plan_id=None, allocate=None):
    return ledger_new_fill(_host, db, market, account, fields, source, broker_id, plan_id, allocate)


def manual_fields(market, body):
    return ledger_manual_fields(market, body, _host)


def save_manual(db, market, body, prepared=None, allocate=None):
    fields, payload = prepared or manual_fields(market, body)
    return ledger_embedded_manual(_host, db, market, body, fields, payload, allocate)


def fill_view(db, fill):
    return ledger_fill_view(db, fill, stamp)


def snapshot_rows(market, body, source):
    return ledger_snapshot_rows(market, body, source, _host)


def save_snapshot(db, market, body, source, prepared=None):
    as_of, account, rows = prepared or snapshot_rows(market, body, source)
    fingerprint = snapshot_fingerprint(as_of, body.complete, source, rows)
    return ledger_embedded_positions(_host, db, market, account, as_of, body.complete, source, rows, fingerprint)


def snapshot_fingerprint(as_of, complete, source, rows):
    return ledger_snapshot_fingerprint(as_of, complete, source, rows, _host)


def ingest_opend(connect_db, account, as_of, rows, fills):
    return ingest_broker(connect_db, account, as_of, rows, fills, provider='opend')


def ingest_broker(connect_db, account, as_of, rows, fills, *, provider, database_path=None):
    from .native_cache import database_error
    return ledger_ingest_broker(_host, connect_db, account, as_of, rows, fills, provider, database_path, database_error)


def get_book(db, market, symbol=None, limit=None, offset=0, kind=None):
    return ledger_embedded_book(_host, db, market, symbol, limit, offset, kind)


def export_book(db, market):
    schema(db)
    return get_book(db, market)


def save_plan(db, market, ident, body, fields=None):
    if fields is None:
        fields = plan_fields(market, body)
    return ledger_embedded_plan(_host, db, market, ident, body, fields)


def delete_plan(db, market, ident):
    return ledger_embedded_delete(db, market, ident)


def link_plan_fill(db, market, plan_id, fill_id, body, unlink=False):
    return ledger_embedded_link(_host, db, market, plan_id, fill_id, body, unlink)


def save_review(db, market, ident, body):
    return ledger_embedded_review(_host, db, market, ident, body)


def reconcile(db, market, body):
    return ledger_embedded_reconcile(_host, db, market, body)


def install(app, agent, connect_db, read_path=None):
    def route(path, method, summary):
        def register(handler):
            agent.add_api_route('/ledger/' + path, handler, methods=[method], summary=summary)
            app.add_api_route('/api/review/ledger/' + path, handler, methods=[method], summary=summary)
            return handler
        return register

    from .native_cache import database_error
    from .plan_autofill import install as install_autofill
    requests = LedgerRequests(_host, connect_db, read_path, database_error)
    install_autofill(route, connect_db, read_path)

    @route('book', 'GET', '按标的查询交易计划、成交及持仓')
    def book(market: Market, symbol: str | None = None, limit: int = Query(200, ge=1, le=1000), offset: int = Query(0, ge=0),
             kind: Literal['stock', 'option'] | None = None):
        return requests.book(market, symbol, limit, offset, kind)

    @route('plans', 'POST', '创建事前交易计划')
    def create_plan(market: Market, body: NewPlan):
        return requests.plan(market, None, body)

    @route('plans/{ident}', 'PUT', '保存交易计划的新版本')
    def edit_plan(market: Market, ident: str, body: UpdatePlan):
        return requests.plan(market, ident, body)

    @route('plans/{ident}', 'GET', '读取计划历次版本与关联成交')
    def get_plan(market: Market, ident: str):
        return requests.detail(market, ident, 'plan')

    @route('plans/{ident}/bars', 'GET', '按所选周期读取已收盘的点位记录和失败状态')
    def get_bar_history(market: Market, ident: str, before: int | None = Query(None, gt=0), limit: int = Query(30,ge=1,le=365)):
        return requests.detail(market, ident, 'bars', before_bar=before or 2**62, limit=limit)

    @route('plans/{ident}/daily', 'GET', '查询收盘跟随点位及止损止盈触及历史')
    def get_daily(market: Market, ident: str, before: date | None = None, limit: int = Query(30, ge=1, le=365)):
        return requests.detail(market, ident, 'daily', before_day=str(before or date.max), limit=limit)

    @route('plans/{ident}', 'DELETE', '删除未被成交或复盘引用的交易计划')
    def remove_plan(market: Market, ident: str):
        return requests.plan(market, ident, None)

    @route('plans/{ident}/fills/{fill_id}', 'PUT', '关联已有成交与事前交易计划')
    def attach_fill(market: Market, ident: str, fill_id: str, body: PlanFillLink):
        return requests.link(market, ident, fill_id, body, False)

    @route('plans/{ident}/fills/{fill_id}', 'DELETE', '解除成交与交易计划关联')
    def detach_fill(market: Market, ident: str, fill_id: str, body: PlanFillLink):
        return requests.link(market, ident, fill_id, body, True)

    @route('fills', 'POST', '手动添加或导入截图中的成交')
    def create_fill(market: Market, body: Fill):
        return requests.manual(market, body)

    @route('fills/{ident}', 'GET', '读取成交、事前计划版本及复盘')
    def get_fill(market: Market, ident: str):
        return requests.detail(market, ident, 'fill')

    @route('positions', 'POST', '同步完整或局部账户持仓截图')
    def positions(market: Market, body: Snapshot):
        return ledger_import_positions(_host, connect_db, market, body, read_path, database_error)

    @route('fills/{ident}/review', 'PUT', '保存逐笔或分组成交复盘')
    def review_fill(market: Market, ident: str, body: TradeReview):
        return requests.review(market, ident, body)

    @route('reconcile', 'POST', '核对手工补录与券商成交并保留原引用')
    def reconcile_fills(market: Market, body: Reconcile):
        return requests.reconcile(market, body)
