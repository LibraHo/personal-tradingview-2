"""Record only explicitly enabled, closed regular-session candles."""
import asyncio
import json
import logging
import sys
from datetime import datetime, timedelta, timezone

from nasmarket_scan_native import (
    plan_enabled, tracker_sweep, tracker_check,
    plan_persist, plan_persist_db, plan_series_level, plan_observe_bar,
)

from . import ledger
from .scan_io import drive
from .plan_daily import LOOKBACK, ZONES, session, report, _native_slots, _native_series, _native_outcome, _native_summary
from .plan_follow import defense_value
from .indicators import calculate

LOG = logging.getLogger(__name__)


def slots(market, period, calendar):
    return _native_slots(market, period, calendar)


class Series:
    def __init__(self, market, period, grid, rows, mode):
        self.cache = {}
        self.indicators = {}
        self.ends, self.bars, self.by_end, self.grid_ends = _native_series(market, period, grid, rows, mode)

    def level(self, version, stamp):
        return plan_series_level(self, version, stamp, ledger.dump, calculate, defense_value)


def observe(market, version, slot, period, series, reference, previous):
    return plan_observe_bar(version, slot, period, series, reference, previous, ledger.now)


def summarize(rows):
    return _native_summary(rows)


def persist(connect, market, plan, rows, calendar, now, *, database_path=None):
    if not rows:
        return
    ident = plan['id']
    with connect() as db:
        ledger.schema(db)
        path = ledger.storage_path(db, database_path()) if database_path else None
        if path is not None and type(rows) is list and type(plan['revision']) is int and -(2**63) <= plan['revision'] < 2**63:
            from .native_cache import database_error
            if plan_persist(path, market, ident, plan['revision'], rows, now, calendar, session,
                            ledger.dump, json.loads, summarize, database_error):
                return
        plan_persist_db(db, market, ident, plan['revision'], rows, now, calendar, session, ledger.dump)


def enabled_plans(connect):
    with ledger.transaction(connect) as db:
        return plan_enabled(db, ledger.plan_record)


class Tracker:
    def __init__(self, connect, calendar, load_bars, database_path=None):
        self.connect,self.calendar,self.load_bars = connect,calendar,load_bars
        self.database_path = database_path
        self.calendars,self.calendar_retry = {},{}
        self.next_check = {}
        self.series_cache = {}

    async def sweep(self, clock=None):
        return await drive(tracker_sweep(sys.modules[__name__], self, clock or datetime.now(timezone.utc)))

    async def check(self, plan, market, today, now, days, grid, feed):
        return await drive(tracker_check(sys.modules[__name__], self, plan, market, today, now, days, grid, feed))
