"""Regular-session boundaries calculated from the selected market calendar."""
from bisect import bisect_right
from datetime import date, datetime, time as local_time, timedelta
from functools import lru_cache
from zoneinfo import ZoneInfo
import os
import time

_native_annotate = None
native_session_fields = None
if os.getenv('NAS_MARKET_RUST_SESSIONS', '1') != '0':
    try:
        from nasmarket_scan_native import annotate_bars as _native_annotate, session_fields as native_session_fields
    except ImportError:
        pass

US_ZONE = ZoneInfo('America/New_York')
CN_ZONE = ZoneInfo('Asia/Shanghai')
PERIOD_LABELS = ('1w', '1mo')


class TradingCalendar:
    def __init__(self, radar):
        self.radar = radar

    def days(self, symbol):
        return self.radar.trading_days(symbol)


def _last_trading_day(day, period, trading_dates):
    if period == '1w':
        start = day - timedelta(days=day.weekday())
        end = start + timedelta(days=6)
    else:
        start = day.replace(day=1)
        end = (day.replace(day=28) + timedelta(days=4)).replace(day=1) - timedelta(days=1)
    index = bisect_right(trading_dates, end.isoformat()) - 1
    if index < 0 or trading_dates[index] < start.isoformat():
        raise ValueError('周期交易日历缺失')
    return date.fromisoformat(trading_dates[index])


@lru_cache(maxsize=4096)
def _session_end(day, us, kind):
    if us:
        clock = local_time(13 if kind == 'MORNING' else 16)
    else:
        clock = local_time(11, 30) if kind == 'MORNING' else local_time(15)
    end = datetime.combine(day, clock, US_ZONE if us else CN_ZONE)
    return end, end.timestamp()


def _close_time(stamp, dt, us, period, days, label, trading_dates):
    day = dt.date()
    if trading_dates is not None:
        day = _last_trading_day(day, period, trading_dates)
    kind = days.get(day.isoformat())
    if kind not in ('WHOLE', 'MORNING', 'AFTERNOON'):
        raise ValueError('交易日历缺失或非交易日：'+str(day))
    end, end_stamp = _session_end(day, us, kind)
    if period in ('1d', '1w', '1mo') or (not us and period == '240m'):
        return end_stamp
    if label == 'end':
        return stamp
    end = min(end, dt+timedelta(minutes=int(period[:-1])))
    if not us and dt.hour < 12:
        end = min(end, dt.replace(hour=11, minute=30, second=0))
    return end.timestamp()


def close_time(stamp, symbol, period, days, label='start'):
    us = symbol.startswith('US.')
    dt = datetime.fromtimestamp(stamp, US_ZONE if us else CN_ZONE)
    trading_dates = sorted(days) if period in PERIOD_LABELS else None
    return _close_time(stamp, dt, us, period, days, label, trading_dates)


def annotate(bars, symbol, period, days, now=None):
    if not bars:
        return []
    now = time.time() if now is None else now
    if _native_annotate is not None and type(days) is dict and type(bars) is list:
        native = _native_annotate(bars, symbol.startswith('US.'), period, days, now)
        if native is not None:
            return native
    return _annotate_python(bars, symbol, period, days, now)


def _annotate_python(bars, symbol, period, days, now):
    us = symbol.startswith('US.')
    zone = US_ZONE if us else CN_ZONE
    trading_dates = sorted(days) if period in PERIOD_LABELS else None
    intraday_end_grid = period.endswith('m') and (us or period != '240m')
    output = []
    for i, bar in enumerate(bars):
        stamp = bar['time']
        label = bar.get('bar_label', 'start')
        start = stamp
        dt = None
        if label == 'end' and intraday_end_grid:
            dt = datetime.fromtimestamp(stamp, zone)
            # Locate the candle in its regular-session grid, including short last bars.
            afternoon = not us and dt.hour >= 13
            anchor = int(dt.replace(hour=13 if afternoon else 9, minute=0 if afternoon else 30,
                                    second=0, microsecond=0).timestamp())
            width = int(period[:-1]) * 60
            start = anchor + ((stamp - 1 - anchor) // width) * width
        try:
            if dt is None:
                dt = datetime.fromtimestamp(stamp, zone)
            end = _close_time(stamp, dt, us, period, days, label, trading_dates)
        except ValueError:
            if i+1 == len(bars):
                raise
            end = stamp if label == 'end' else bars[i+1]['time']
        output.append({**bar, 'open_time': start, 'close_time': end, 'confirmed': end <= now})
    return output


def expected_day(symbol, days, now=None):
    now = time.time() if now is None else now
    eligible = []
    for day in days:
        dt = datetime.fromisoformat(day).replace(tzinfo=ZoneInfo('America/New_York' if symbol.startswith('US.') else 'Asia/Shanghai'))
        if close_time(dt.timestamp(), symbol, '1d', days)+120 <= now:
            eligible.append(day)
    return max(eligible) if eligible else None


def latest_intraday_close(symbol, period, days, now=None):
    now=time.time() if now is None else now
    us=symbol.startswith('US.')
    dt=datetime.fromtimestamp(now,ZoneInfo('America/New_York' if us else 'Asia/Shanghai'))
    if str(dt.date()) not in days:return None
    opening=dt.replace(hour=9,minute=30,second=0,microsecond=0)
    end=datetime.fromtimestamp(close_time(now,symbol,'1d',days),dt.tzinfo)
    if dt>=end:return end.timestamp()
    cutoff=min(dt,end)
    if not us:
        if dt.hour>=13:opening=opening.replace(hour=13,minute=0)
        else:cutoff=min(cutoff,dt.replace(hour=11,minute=30,second=0,microsecond=0))
    if cutoff<opening:return None
    seconds=int(period[:-1])*60
    if cutoff==end:return end.timestamp()
    intervals = int((cutoff-opening).total_seconds()//seconds)
    if not intervals:
        return opening.replace(hour=11, minute=30).timestamp() if not us and opening.hour == 13 else None
    return opening.timestamp()+intervals*seconds
