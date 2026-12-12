"""Durable, market-separated trading journals and discipline reviews."""
import json
import re
import time
import uuid
from typing import Literal

from fastapi import APIRouter, Depends, FastAPI, HTTPException, Query, Request
from fastapi.security import HTTPAuthorizationCredentials
from pydantic import BaseModel, ConfigDict, Field
from nasmarket_scan_native import (
    review_schema, scoped_require, review_backlinks, review_entry_db, review_merge_day,
    review_rule_db, review_rules_db as rules,
    review_dashboard as _native_dashboard, review_mentions as _native_mentions,
    review_annotate, review_dates, review_init_db as init_schema, review_embedded_dashboard,
    review_embedded_days, review_embedded_export,
    review_rules as _native_rules, review_save_rule as _native_save_rule,
    review_days as _native_days, review_save_entry as _native_save_entry,
)
from .scan_api import bearer, token_scopes
from . import ledger, ledger_broker
from .native_cache import database_error


Market = Literal['CN', 'US']
REVIEW_SCHEMA, DEFAULT_RULES = review_schema()
SYMBOL_PATTERNS = {'CN': r'(?:SH|SZ)\.[0-9]{6}', 'US': r'US\.[A-Z0-9.]{1,12}'}
MENTION_PATTERNS = {market: re.compile(r'\[\[(' + pattern + r')(?:\|([^\[\]|\r\n]{1,80}))?\]\]', re.I | re.ASCII)
                    for market, pattern in SYMBOL_PATTERNS.items()}

class Input(BaseModel):
    model_config = ConfigDict(extra='forbid')


class RuleCreate(Input):
    title: str = Field(min_length=1, max_length=120)


class RuleUpdate(RuleCreate):
    active: bool
    revision: int = Field(ge=1)


class RelatedSymbol(Input):
    symbol: str = Field(min_length=1, max_length=24)
    name: str = Field(default='', max_length=80)
    note: str = Field(default='', max_length=2000)


class DailyInput(Input):
    revision: int = Field(default=0, ge=0)
    traded: bool
    violations: list[str] = Field(default_factory=list, max_length=100)
    symbols: list[RelatedSymbol] = Field(default_factory=list, max_length=50)
    context: str = Field(default='', max_length=5000)
    reason: str = Field(default='', max_length=5000)
    lesson: str = Field(default='', max_length=5000)
    plan: str = Field(default='', max_length=5000)


class WeeklyInput(Input):
    revision: int = Field(default=0, ge=0)
    focus_rule_id: str = Field(default='', max_length=64)
    action: str = Field(default='', max_length=5000)
    summary: str = Field(default='', max_length=5000)


class DailyPatch(DailyInput):
    revision: int = Field(ge=0)
    traded: bool = True


class DailyReplace(DailyInput):
    revision: int = Field(ge=0)


class WeeklyReplace(WeeklyInput):
    revision: int = Field(ge=0)


def day_with_mentions(entry):
    return review_annotate(entry, _native_mentions, MENTION_PATTERNS)


def install(app: FastAPI, connect_db, database_path=None):
    def authorize(request: Request, credential: HTTPAuthorizationCredentials | None = Depends(bearer)):
        scoped_require(token_scopes(connect_db, credential), request.method, request.url.path, True)

    agent = APIRouter(prefix='/api/v1/review', tags=['每日复盘 API'], dependencies=[Depends(authorize)])
    def review_path(db):
        path = database_path() if database_path else None
        return ledger.storage_path(db, path)

    ledger.install(app, agent, connect_db, read_path=review_path)
    ledger_broker.install(app, agent, connect_db)

    @agent.get('/ledger/backlinks', summary='查找引用计划或成交的每日及每周复盘')
    @app.get('/api/review/ledger/backlinks')
    def backlinks(market: Market, kind: Literal['plan', 'fill'], id: str = Query(pattern='^[a-f0-9]{32}$')):
        with connect_db() as db:
            init_schema(db)
            ledger.schema(db)
            result = ledger.native_record(review_path(db), market, id, kind+'_refs')
            if result is not None:
                return result
            return review_backlinks(db, market, kind, id)

    def prepare_write(db):
        init_schema(db)
        ledger.schema(db)
        return review_path(db)

    def save_rule(db, market, rule_id, title, created, active, revision):
        path = prepare_write(db)
        if path is not None and revision <= 2**63-1:
            status, result = _native_save_rule(path, market, rule_id, title, created, active, revision, database_error)
            if status == 200:
                return json.loads(result)
            if status:
                raise HTTPException(status, result)
        db.execute('BEGIN IMMEDIATE')
        return review_rule_db(db, market, rule_id, title, created, active, revision)

    @agent.get('/dashboard', summary='读取每日复盘、每周统计和历史索引')
    @app.get('/api/review/dashboard')
    def dashboard(market: Market, day: str):
        dates = review_dates(day)
        with connect_db() as db:
            init_schema(db)
            path = review_path(db)
            if path is not None:
                result = _native_dashboard(path, market, dates, database_error)
                if result is not None:
                    return json.loads(result)
            return review_embedded_dashboard(db, market, dates, day_with_mentions)

    @agent.get('/rules', summary='列出交易纪律及其版本、启停状态')
    def list_rules(market: Market, active: bool | None = None):
        with connect_db() as db:
            init_schema(db)
            path = review_path(db)
            if path is not None:
                rows = _native_rules(path, market, database_error, active)
                if rows is not None:
                    return {'items': json.loads(rows)}
            return {'items': rules(db, market, active)}

    @agent.post('/rules', summary='新增交易纪律')
    @app.post('/api/review/rules')
    def add_rule(market: Market, body: RuleCreate):
        title = body.title.strip()
        if not title:
            raise HTTPException(422, '请输入交易纪律')
        with connect_db() as db:
            return save_rule(db, market, uuid.uuid4().hex, title, time.time(), True, 0)

    @agent.put('/rules/{rule_id}', summary='修改纪律名称、停用或重新启用')
    @app.put('/api/review/rules/{rule_id}')
    def update_rule(rule_id: str, market: Market, body: RuleUpdate):
        title = body.title.strip()
        if not title:
            raise HTTPException(422, '请输入交易纪律')
        with connect_db() as db:
            return save_rule(db, market, rule_id, title, 0, body.active, body.revision)

    def merge_day(old, body):
        return DailyInput.model_validate(review_merge_day(old, body.model_dump(exclude_unset=True)))

    def save_entry(db, market, day, body, *, weekly=False, partial=False):
        path = prepare_write(db)
        if path is not None and body.revision < 2**63-1:
            def merge(raw):
                return json.dumps(merge_day(json.loads(raw), body).model_dump())
            status, result = _native_save_entry(path, market, day, weekly, body.revision,
                                                '' if partial else json.dumps(body.model_dump()),
                                                merge, time.time, database_error)
            if status == 200:
                return json.loads(result)
            if status:
                raise HTTPException(status, result)
        db.execute('BEGIN IMMEDIATE')
        return review_entry_db(db, market, day, weekly, body, merge_day if partial else None, time.time)

    def write_day(day: str, market: Market, body: DailyInput, partial=False):
        review_dates(day)
        with connect_db() as db:
            result = save_entry(db, market, day, body, partial=partial)
        return day_with_mentions(result)

    @app.put('/api/review/days/{day}')
    def save_day(day: str, market: Market, body: DailyInput):
        return write_day(day, market, body)

    @agent.put('/days/{day}', summary='用完整内容创建或替换当日复盘')
    def replace_day(day: str, market: Market, body: DailyReplace):
        return write_day(day, market, body)

    @agent.patch('/days/{day}', summary='创建复盘或只更新提供的字段')
    def patch_day(day: str, market: Market, body: DailyPatch):
        if not body.model_fields_set - {'revision'}:
            raise HTTPException(422, '请提供至少一个复盘字段')
        return write_day(day, market, body, partial=True)

    def day_page(market, start, end, before, limit):
        with connect_db() as db:
            init_schema(db)
            path = review_path(db)
            if path is not None:
                result = _native_days(path, market, start, end, before, limit, database_error)
                if result is not None:
                    return json.loads(result)
            return review_embedded_days(db, market, start, end, before, limit, day_with_mentions)

    @agent.get('/days/{day}', summary='读取单日复盘及其版本')
    def get_day(day: str, market: Market):
        review_dates(day)
        items = day_page(market, day, day, '2100-01-01', 1)['items']
        if not items or items[0] is None:
            raise HTTPException(404, '此日期尚未复盘')
        return items[0]

    @agent.get('/days', summary='按日期倒序分页读取复盘')
    def list_days(market: Market, start: str | None = None, end: str | None = None,
                  before: str | None = None, limit: int = Query(20, ge=1, le=100)):
        for value in (start, end, before):
            if value is not None:
                review_dates(value)
        if start and end and start > end:
            raise HTTPException(422, '起始日期不能晚于结束日期')
        return day_page(market, start or '2000-01-01', end or '2099-12-31', before or '2100-01-01', limit)

    @app.put('/api/review/weeks/{day}')
    def save_week(day: str, market: Market, body: WeeklyInput):
        start = review_dates(day)[1]
        with connect_db() as db:
            return save_entry(db, market, start, body, weekly=True)

    @agent.get('/weeks/{day}', summary='读取该日期所属周的总结及违规统计')
    def get_week(day: str, market: Market):
        result = dashboard(market, day)
        return {key: result[key] for key in ('market', 'week_start', 'week_end', 'weekly', 'previous_weekly', 'stats')}

    @agent.put('/weeks/{day}', summary='保存重点纪律、行动和周总结')
    def replace_week(day: str, market: Market, body: WeeklyReplace):
        return save_week(day, market, body)

    @agent.get('/export', summary='导出当前市场全部已保存的复盘数据')
    @app.get('/api/review/export')
    def export(market: Market):
        with connect_db() as db:
            init_schema(db)
            ledger.schema(db)
            path = review_path(db)
            if path is not None:
                result = ledger.native_book(path, market, export=time.time())
                if result is not None:
                    return result
            return review_embedded_export(db, market, time.time, ledger.export_book, day_with_mentions)

    app.include_router(agent)
