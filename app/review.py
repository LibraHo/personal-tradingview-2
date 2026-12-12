"""Durable, market-separated trading journals and discipline reviews."""
import re
from typing import Literal

from fastapi import APIRouter, Depends, FastAPI, Query, Request
from fastapi.security import HTTPAuthorizationCredentials
from pydantic import BaseModel, ConfigDict, Field
from nasmarket_scan_native import (
    ReviewJournal, review_schema, scoped_require, review_mentions as _native_mentions,
    review_annotate, review_dates, review_init_db as init_schema, review_embedded_dashboard,
    review_embedded_days, review_embedded_export, review_rules_db as rules,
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
            return ledger.read_record(db, review_path(db), market, id, kind+'_refs')

    journal = ReviewJournal(connect_db, review_path, ledger, day_with_mentions, DailyInput, database_error)

    @agent.get('/dashboard', summary='读取每日复盘、每周统计和历史索引')
    @app.get('/api/review/dashboard')
    def dashboard(market: Market, day: str):
        return journal.dashboard(market, day)

    @agent.get('/rules', summary='列出交易纪律及其版本、启停状态')
    def list_rules(market: Market, active: bool | None = None):
        return journal.rules(market, active)

    @agent.post('/rules', summary='新增交易纪律')
    @app.post('/api/review/rules')
    def add_rule(market: Market, body: RuleCreate):
        return journal.rule(market, body)

    @agent.put('/rules/{rule_id}', summary='修改纪律名称、停用或重新启用')
    @app.put('/api/review/rules/{rule_id}')
    def update_rule(rule_id: str, market: Market, body: RuleUpdate):
        return journal.rule(market, body, rule_id)

    @app.put('/api/review/days/{day}')
    def save_day(day: str, market: Market, body: DailyInput):
        return journal.save(market, day, body)

    @agent.put('/days/{day}', summary='用完整内容创建或替换当日复盘')
    def replace_day(day: str, market: Market, body: DailyReplace):
        return journal.save(market, day, body)

    @agent.patch('/days/{day}', summary='创建复盘或只更新提供的字段')
    def patch_day(day: str, market: Market, body: DailyPatch):
        return journal.save(market, day, body, partial=True)

    @agent.get('/days/{day}', summary='读取单日复盘及其版本')
    def get_day(day: str, market: Market):
        return journal.days(market, day, single=True)

    @agent.get('/days', summary='按日期倒序分页读取复盘')
    def list_days(market: Market, start: str | None = None, end: str | None = None,
                  before: str | None = None, limit: int = Query(20, ge=1, le=100)):
        return journal.days(market, start, end, before, limit)

    @app.put('/api/review/weeks/{day}')
    def save_week(day: str, market: Market, body: WeeklyInput):
        return journal.save(market, day, body, weekly=True)

    @agent.get('/weeks/{day}', summary='读取该日期所属周的总结及违规统计')
    def get_week(day: str, market: Market):
        return journal.dashboard(market, day, weekly=True)

    @agent.put('/weeks/{day}', summary='保存重点纪律、行动和周总结')
    def replace_week(day: str, market: Market, body: WeeklyReplace):
        return save_week(day, market, body)

    @agent.get('/export', summary='导出当前市场全部已保存的复盘数据')
    @app.get('/api/review/export')
    def export(market: Market):
        return journal.export(market)

    app.include_router(agent)
