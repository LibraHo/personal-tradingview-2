"""Post-close observations for journal plans. Never places or modifies an order."""
import asyncio
import logging
import sys
from datetime import date, datetime, time, timedelta, timezone
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    plan_backfill, plan_tracking_worker, plan_observe_day, plan_store_day, plan_report,
    plan_session as _native_session, plan_slots as _native_slots,
    plan_reference as _native_reference, plan_series as _native_series,
    plan_outcome as _native_outcome, plan_summary as _native_summary,
)

from . import ledger
from .scan_io import drive
from .plan_follow import defense_value

LOG = logging.getLogger(__name__)
ZONES = {'CN': ZoneInfo('Asia/Shanghai'), 'US': ZoneInfo('America/New_York')}
LOOKBACK = 30

def session(market, day, kind):
    if _native_session and type(market) is str and type(day) is str and type(kind) is str:
        value = _native_session(market, day, kind)
        if value is not None:
            return value
    zone = ZONES[market]
    opening = time(9,30) if kind != 'AFTERNOON' else time(13)
    closing = (time(11,30) if kind=='MORNING' else time(15)) if market=='CN' else time(13 if kind=='MORNING' else 16)
    d = date.fromisoformat(day)
    return tuple(datetime.combine(d,t,zone).timestamp() for t in (opening,closing))


def reference_slice(rows, period, market, days, day):
    """Use completed candles through the regular-session close; reject a stale final period."""
    cutoff = session(market,day,days[day])[1]
    if (_native_reference and type(rows) is list and type(days) is dict and
            type(period) is str and type(market) is str and type(day) is str):
        result = _native_reference(rows, period, market, days, day, cutoff)
        if result is not None:
            return result
    def bucket(d):
        if period == '1w':
            return date.fromisoformat(d).isocalendar()[:2]
        if period == '1mo':
            return d[:7]
        return d
    if period in ('1w','1mo'):
        # Determine completion from the full calendar, including future sessions.
        ends = {}
        for d in sorted(days):
            ends[bucket(d)] = d
        expected = max((d for d in ends.values() if d <= day),default=None)
        subset = [b for b in rows if ends.get(bucket(b['trade_date']),b['trade_date'])<=day]
        return subset if expected and subset and bucket(subset[-1]['trade_date'])==bucket(expected) else []
    if period=='1d' or (market=='CN' and period=='240m'):
        subset = [b for b in rows if b['trade_date']<=day]
        return subset if subset and subset[-1]['trade_date']==day else []
    span = int(period[:-1])*60
    subset = [b for b in rows if b['time'] < cutoff and
              (b.get('mode','regular')=='regular' or b['time']+span<=cutoff)]
    if not subset or subset[-1]['trade_date']!=day or subset[-1]['time']+span < cutoff:
        return []
    return subset


def observation(plan, market, day, days, daily, refs, previous, prior_record=None):
    return plan_observe_day(plan, market, day, days, daily, refs, previous, prior_record, sys.modules[__name__])


def store_day(connect,market,ident,record,expected_revision):
    with ledger.transaction(connect,True) as db:
        plan_store_day(db, market, ident, record, expected_revision, ledger.dump)


def report(connect,market,ident,expected,error):
    with ledger.transaction(connect,True) as db:
        plan_report(db, market, ident, expected, error, ledger.now)


async def sweep(connect, calendar, load_bars, clock=None, *, long_only=False):
    from .plan_tracking import enabled_plans
    return await drive(plan_backfill(sys.modules[__name__], connect, calendar, load_bars,
                                     clock or datetime.now(timezone.utc), long_only, enabled_plans))


async def run(connect, calendar, load_bars, database_path=None):
    from .plan_tracking import Tracker
    tracker = Tracker(connect, calendar, load_bars, database_path)
    await drive(plan_tracking_worker(sys.modules[__name__], tracker, asyncio.get_running_loop()))
