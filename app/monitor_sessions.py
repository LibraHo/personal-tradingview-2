"""Intersect recurring monitor windows with the exchange calendar. Timestamps are UTC seconds."""
from dataclasses import dataclass, replace
from datetime import datetime, time, timedelta
import os
import re
from zoneinfo import ZoneInfo

_native_windows = _native_slot = _native_fixed = None
if os.getenv('NAS_MARKET_RUST_SESSIONS', '1') != '0':
    try:
        from nasmarket_scan_native import (monitor_windows as _native_windows, monitor_slot as _native_slot,
                                           monitor_fixed as _native_fixed)
    except ImportError:
        pass

ZONES = {'CN': ZoneInfo('Asia/Shanghai'), 'US': ZoneInfo('America/New_York')}
DEFAULTS = {'CN': [(570,690),(780,900)], 'US': [(570,960)]}
CLOCK = re.compile(r'(?:[01]\d|2[0-3]):[0-5]\d')


def minute(value):
    hour, mins = map(int,value.split(':'))
    return 60*hour+mins


def validate_windows(value):
    if value is None:
        return {}
    if not isinstance(value,dict) or set(value)-ZONES.keys():
        raise ValueError('监控时段市场须为 CN 或 US')
    normalized = {}
    for market in sorted(value):
        windows = value[market]
        if not isinstance(windows,list) or not 1<=len(windows)<=8:
            raise ValueError('每个市场须设置 1–8 段时间')
        used = {True:[], False:[]}
        window_zone = None
        for item in windows:
            if (not isinstance(item,dict) or set(item)-{'start','end','basis','timezone'} or
                any(not isinstance(item.get(k),str) or not CLOCK.fullmatch(item[k]) for k in ('start','end'))):
                raise ValueError('监控时段须填写 HH:MM 格式的开始和结束时间')
            zone=item.get('timezone',ZONES[market].key)
            if zone not in (ZONES[market].key,ZONES['CN'].key):
                raise ValueError('监控时段时区须为交易所时区或北京时间')
            if window_zone is not None and zone!=window_zone:
                raise ValueError('同一市场的监控时段须使用同一时区')
            window_zone=zone
            review = 'basis' in item
            if review and (market!='CN' or item['basis']!='close'):
                raise ValueError('A 股盘后复查须使用收盘行情')
            a,b = minute(item['start']),minute(item['end'])
            if a==b or (market=='CN' and a>b):
                raise ValueError('同一时段的起止时间须不同，A 股时段不能跨日')
            if review and a<900:
                raise ValueError('A 股盘后复查的开始时间须在 15:00 或以后')
            if market=='CN' and not review and not any(max(a,start)<min(b,end) for start,end in DEFAULTS['CN']):
                raise ValueError('A 股窗口须覆盖上午或下午的交易时间')
            occupied = [(a,b)] if a<b else [(a,1440),(0,b)]
            for start,end in occupied:
                if any(max(start,x)<min(end,y) for x,y in used[review]):
                    raise ValueError('同一市场的监控时段不能重叠')
            used[review].extend(occupied)
        normalized[market] = [dict(w) for w in sorted(windows,key=lambda w:w['start'])]
    return normalized


@dataclass(frozen=True)
class SessionWindow:
    start: float
    end: float
    mode: str
    trade_day: str
    # Last instant allowed for market-data requests (a fixed close runs within its minute).
    deadline: float
    regular_close: float | None = None

    def close_for(self, period):
        # Mainland review rechecks the last regular bar. US minutes continue trading after close.
        return self.regular_close if self.mode=='regular' or not period.endswith('m') else None


def market_of(code):
    return 'US' if code.startswith('US.') else 'CN'


def scope_markets(scope):
    if scope.get('market') in ZONES:
        return [scope['market']]
    if scope.get('kind') in ('symbols','members') and scope.get('symbols'):
        return sorted({market_of(code) for code in scope['symbols']})
    if scope.get('kind')=='groups' and scope.get('groups'):
        prefixes={group.partition(':')[0] for group in scope['groups']}
        if prefixes<=ZONES.keys():
            return sorted(prefixes)
    return list(ZONES)


def market_segments(market, kind):
    if kind not in ('WHOLE','MORNING','AFTERNOON'):
        return []
    if market=='CN':
        segments=[(a,b,'regular') for a,b in DEFAULTS['CN'] if not
                  ((kind=='MORNING' and a>=780) or (kind=='AFTERNOON' and a<780))]
    else:
        closing=780 if kind=='MORNING' else 960
        segments=[(-240,240,'all'),(240,570,'extended'),(570,closing,'regular'),(closing,1020 if kind=='MORNING' else 1200,'extended')]
    return segments


def windows_for(monitor, market, now, kind, previous_close=False):
    """Intersect the operator's local intervals with an actual (possibly shortened) session."""
    if _native_windows is not None and type(monitor) is dict and (kind is None or type(kind) is str):
        spans = _native_windows(monitor, market, now, kind, previous_close, False, False)
        if spans is not None:
            return [SessionWindow(*span) for span in spans]
    zone = ZONES[market]
    local = datetime.fromtimestamp(now-60 if previous_close else now,zone)
    # The US overnight session opens on the evening before the exchange trade date.
    trade_day=local.date()+timedelta(days=int(market=='US' and local.hour>=20))
    if trade_day.weekday()>=5 or kind not in ('WHOLE','MORNING','AFTERNOON'):
        return []
    midnight=datetime.combine(trade_day,time.min,zone)
    custom=(monitor.get('session_windows') or {}).get(market)
    window_zone=ZoneInfo(custom[0].get('timezone',zone.key)) if custom else zone
    spans=[(minute(w['start']),minute(w['end']),w.get('basis')) for w in custom] if custom else [
        (start,end,None) for start,end in DEFAULTS[market]]
    segments=market_segments(market,kind)
    regular_end=max(end for _,end,mode in segments if mode=='regular')
    regular_close=(midnight+timedelta(minutes=regular_end)).timestamp()
    # A single exchange day can include the previous local evening or the
    # following Beijing morning. Anchor the recurring windows in their own zone.
    first_day=(midnight+timedelta(minutes=segments[0][0])).astimezone(window_zone).date()
    last_day=(midnight+timedelta(minutes=segments[-1][1])).astimezone(window_zone).date()
    day_starts=[datetime.combine(first_day+timedelta(days=offset),time.min,window_zone)
                for offset in range(-1,(last_day-first_day).days+1)]
    segment_times=[((midnight+timedelta(minutes=opening)).timestamp(),
                    (midnight+timedelta(minutes=closing)).timestamp(),mode)
                   for opening,closing,mode in segments]
    result=[]
    for start,end,basis in spans:
        if basis=='close':
            t0=(midnight+timedelta(minutes=max(start,regular_end))).timestamp()
            t1=(midnight+timedelta(minutes=end)).timestamp()
            result.append(SessionWindow(t0,t1,'regular',trade_day.isoformat(),t1,regular_close))
            continue
        for day_start in day_starts:
            a=(day_start+timedelta(minutes=start)).timestamp()
            b=(day_start+timedelta(minutes=end,days=int(end<start))).timestamp()
            for opening,closing,mode in segment_times:
                # The regular preset follows the exchange close, including half days.
                if market=='US' and window_zone==zone and mode!='regular' and (start,end)==DEFAULTS['US'][0]:
                    continue
                t0=max(a,opening)
                t1=min(b,closing)
                if t0<t1:
                    close=regular_close if mode=='extended' and opening==regular_close else None
                    result.append(SessionWindow(t0,t1,mode,trade_day.isoformat(),t1,close))
    return result


def active_session(monitor,market,now,kind,close_slot=False,previous_close=False):
    if _native_windows is not None and type(monitor) is dict and (kind is None or type(kind) is str):
        spans = _native_windows(monitor, market, now, kind, previous_close, close_slot, True)
        if spans is not None:
            return SessionWindow(*spans[0]) if spans else None
    spans=windows_for(monitor,market,now,kind,previous_close)
    if close_slot:
        # At a shared boundary select the completed bar's session before the next session.
        for w in spans:
            if w.end<=now<w.end+60:
                return replace(w,deadline=w.end+60)
    return next((w for w in spans if w.start<=now<w.end),None)


def fixed_now(monitor,market,now,kind):
    if _native_fixed is not None and type(monitor) is dict and (kind is None or type(kind) is str):
        match = _native_fixed(monitor, market, now, kind)
        if match is not None:
            return match
    schedule=monitor.get('schedule')
    if not schedule:return False
    clock=datetime.fromtimestamp(now,ZoneInfo(schedule['timezone']))
    if clock.weekday() not in schedule['weekdays']:return False
    values=set(schedule['times'])
    if schedule['timezone']==ZONES[market].key:
        close='15:00' if market=='CN' else '16:00'
        legacy='15:05' if market=='CN' else '16:05'
        if 'session_windows' not in monitor and legacy in values:
            values.remove(legacy)
            values.add(close)
        custom=(monitor.get('session_windows') or {}).get(market)
        is_regular=not custom or (custom[0].get('timezone',ZONES[market].key)==ZONES[market].key and
                   sorted((minute(w['start']),minute(w['end'])) for w in custom)==DEFAULTS[market])
        if kind=='MORNING' and is_regular and close in values:
            values.remove(close)
            values.add('11:30' if market=='CN' else '13:00')
    return clock.strftime('%H:%M') in values
