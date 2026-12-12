"""Post-close observations for journal plans. Never places or modifies an order."""
import asyncio
import logging
import sys
from datetime import date, datetime, time, timedelta, timezone
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    DailyReview, plan_observe_day, plan_reference_sessions, plan_reference_request,
    plan_complete_days, plan_prior_day, plan_store_day, plan_report,
    plan_session as _native_session, plan_slots as _native_slots,
    plan_reference as _native_reference, plan_series as _native_series,
    plan_outcome as _native_outcome, plan_summary as _native_summary,
)

from . import ledger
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
    now = clock or datetime.now(timezone.utc)
    calendars, cache = {}, {}
    async def history(symbol,period,mode):
        key = symbol,period,mode
        if key not in cache:
            window = {} if period in ('1d','1w','1mo','240m','120m','60m') else {'days': LOOKBACK+10}
            response = await load_bars(symbol,period,mode,limit=10000,refresh=True,**window)
            if response.get('stale') or response.get('revalidate'):
                raise ValueError('行情尚未更新，等待重试')
            cache[key] = sorted(response['bars'],key=lambda b:b['time'])
        return cache[key]
    from .plan_tracking import enabled_plans
    for market,plan in await asyncio.to_thread(enabled_plans,connect):
        versions = plan['history']
        if long_only and (plan.get('details') or {}).get('tracking_period') not in ('1w','1mo'):
            continue
        ident,symbol = plan['id'],plan['symbol']
        review = DailyReview()
        try:
            if market not in calendars:
                calendars[market] = await asyncio.to_thread(calendar.days,symbol)
            days = calendars[market]
            today = now.astimezone(ZONES[market]).date()
            with ledger.transaction(connect) as db:
                complete = plan_complete_days(db, market, ident)
            missing = review.schedule(market, days, versions, complete, today-timedelta(days=LOOKBACK),
                                      today, now.timestamp(), long_only, session)
            if not missing:
                continue
            daily = {b['trade_date']:b for b in await history(symbol,'1d','regular')}
            issues = []
            for day,version,previous in missing:
                if day not in daily:
                    issues.append(day+' 缺少日线')
                    continue
                request = plan_reference_request(version, market, True)
                refs = []
                if request:
                    period, mode = request
                    try:
                        refs = await history(symbol,period,mode)
                    except Exception:
                        refs = []
                    refs = plan_reference_sessions(refs, mode)
                with ledger.transaction(connect) as db:
                    prior = plan_prior_day(db, market, ident, previous)
                row = await asyncio.to_thread(observation, version, market, day, days, daily[day], refs, previous, prior)
                await asyncio.to_thread(store_day,connect,market,ident,row,plan['revision'])
                if request and (row['close_stop'] is None or (row['full_session'] and row['open_stop'] is None)):
                    issues.append(day+' 跟随点位待确认')
            report(connect,market,ident,review.expected,'、'.join(issues) or None)
        except Exception as exc:
            LOG.warning('Plan daily check %s failed (%s)',ident,type(exc).__name__)
            report(connect,market,ident,review.expected,'行情或交易日历暂不可用，等待重试')


async def run(connect,calendar,load_bars,database_path=None):
    from .plan_tracking import Tracker
    tracker = Tracker(connect,calendar,load_bars,database_path)
    loop = asyncio.get_running_loop()
    next_long = 0
    while True:
        try:
            await tracker.sweep()
            if loop.time()>=next_long:
                await sweep(connect,calendar,load_bars,long_only=True)
                next_long = loop.time()+1800
        except Exception:
            LOG.exception('Plan tracking worker failed')
        await asyncio.sleep(60)
