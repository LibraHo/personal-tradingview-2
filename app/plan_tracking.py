"""Record only explicitly enabled, closed regular-session candles."""
import asyncio
import json
import logging
import sys
from datetime import date, datetime, timedelta, timezone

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
    """Exchange session intervals; a shortened final candle closes at the session boundary."""
    if _native_slots and type(market) is str and type(period) is str and type(calendar) is dict:
        result = _native_slots(market, period, calendar)
        if result is not None:
            return result
    result, groups = [], {}
    for day,kind in sorted(calendar.items()):
        if kind not in ('WHOLE','MORNING','AFTERNOON'):
            continue
        start,end = (int(x) for x in session(market,day,kind))
        if period in ('1w','1mo'):
            key = date.fromisoformat(day).isocalendar()[:2] if period=='1w' else day[:7]
            groups[key] = (groups.get(key,(start,))[0],end,day)
        elif period=='1d' or (market=='CN' and period=='240m'):
            result.append((start,end,day))
        else:
            spans = [(start,end)]
            if market=='CN' and kind=='WHOLE':
                spans = [(start,start+7200),(end-7200,end)]
            width = int(period[:-1])*60
            for a,b in spans:
                result.extend((s,min(s+width,b),day) for s in range(a,b,width))
    return list(groups.values()) if groups else result


def label_key(period, market, day, stamp):
    if period=='1w':
        return date.fromisoformat(day).isocalendar()[:2]
    if period=='1mo':
        return day[:7]
    return day if period=='1d' or (market=='CN' and period=='240m') else stamp


class Series:
    def __init__(self, market, period, grid, rows, mode):
        self.ends, self.bars, self.by_end = [], [], {}
        self.cache = {}
        self.indicators = {}
        if (_native_series and type(grid) is list and type(rows) is list and
                type(market) is str and type(period) is str and type(mode) is str):
            indexed = _native_series(market, period, grid, rows, mode)
            if indexed is not None:
                self.ends, self.bars, self.by_end, self.grid_ends = indexed
                return
        self.grid_ends = [s[1] for s in grid]
        grid_close_times = set(self.grid_ends)
        closes = {label_key(period,market,d,a):b for a,b,d in grid}
        for r in sorted(rows,key=lambda item:item['time']):
            key = label_key(period,market,r['trade_date'],r['time'])
            end_label = r.get('bar_label') == 'end' and period.endswith('m') and not (market == 'CN' and period == '240m')
            if end_label:
                end = r['time'] if r['time'] in grid_close_times else None
            else:
                end = closes.get(key)
            if end is not None:
                self.by_end[end] = r
            elif r['trade_date'] < grid[0][2]:
                # Pre-calendar warm-up precedes every evaluation in the tracking window.
                end = r['time']
            elif mode!='regular' and period.endswith('m') and r.get('session')!='regular':
                if mode=='extended' and r.get('session')=='overnight':
                    continue
                end = r['time'] if end_label else r['time']+int(period[:-1])*60
            else:
                continue
            self.ends.append(end)
            self.bars.append(r)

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
