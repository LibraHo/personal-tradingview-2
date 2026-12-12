"""Generate a form patch on explicit request. This endpoint never writes a plan."""
import sys
import logging
import uuid
from datetime import datetime, timedelta, timezone
from typing import Literal

from fastapi import HTTPException, Query
from pydantic import Field

from nasmarket_scan_native import (
    PlanFillRequests, plan_fill_agent, plan_fill_suggest, plan_fill_claim, plan_fill_finish, plan_fill_history,
)

from .agent_client import complete
from .analysis_drawings import fibonacci_for_frame
from .agent_settings import active_config, server_config
from .market_analysis import Chart, COLUMNS, SYMBOL, reference_periods, sample
from .ledger import Input, Market, Note, PlanDetails, PlanPeriod, Positive


class FormDraft(Input):
    request_id: str = Field(default_factory=lambda:uuid.uuid4().hex, pattern='^[a-f0-9]{32}$')
    symbol: str = Field(max_length=32)
    period: PlanPeriod
    side: Literal['BUY', 'SELL']
    details: PlanDetails
    size: str = Field(default='', max_length=2000)
    stop: Positive | None = None
    last_close: Positive | None = None


class Suggestions(Input):
    title: str = Field(default='', max_length=100)
    entry_note: Note = ''
    exit_note: Note = ''
    risk_note: Note = ''


def agent_text(url, token, agent_id, facts, blanks):
    return plan_fill_agent(sys.modules[__name__], url, token, agent_id, facts, blanks)


def autofill(market:Market, body:FormDraft, config):
    return plan_fill_suggest(sys.modules[__name__], market, body, config)


def install(route, connect_db, read_path=None):
    from .ledger import schema, now, stamp
    from .native_cache import database_error

    def storage(db):
        schema(db)
        path = read_path(db) if read_path else None
        return (path, db.execute('PRAGMA busy_timeout').fetchone()[0]) if path is not None else (None, 0)

    runs = PlanFillRequests(sys.modules[__name__], connect_db, storage, now, database_error)

    @route('autofill', 'POST', '一键填写当前交易计划草稿')
    def fill(market:Market, body:FormDraft):
        return runs.fill(market, body)

    @route('autofill/history','GET','按标的或请求编号查看填表记录')
    def history(market:Market, symbol:str | None=None, request_id:str | None=Query(None,pattern='^[a-f0-9]{32}$')):
        return runs.history(market, symbol, request_id, stamp(datetime.now(timezone.utc)-timedelta(minutes=4)))
