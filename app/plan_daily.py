"""Post-close observations for journal plans. Never places or modifies an order."""
import asyncio
import logging
import sys
from datetime import datetime, timedelta, timezone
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
    return _native_session(market, day, kind)


def reference_slice(rows, period, market, days, day):
    cutoff = session(market, day, days[day])[1]
    return _native_reference(rows, period, market, days, day, cutoff)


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
