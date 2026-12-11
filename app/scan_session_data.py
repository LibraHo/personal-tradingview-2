"""US extended-session intraday candles and monitor decision windows."""
from datetime import date, datetime, time as wall_time, timedelta
from math import isfinite

from .monitor_sessions import ZONES, market_segments


def us_segments(days, mode):
    zone = ZONES['US']
    result = {}
    for day, kind in days.items():
        midnight = datetime.combine(date.fromisoformat(day), wall_time.min, zone)
        segments = []
        for start, end, segment_mode in market_segments('US', kind):
            if (segment_mode == 'all' and mode != 'all') or (mode=='regular' and segment_mode!='regular'):
                continue
            name = ('overnight' if segment_mode == 'all' else 'regular' if segment_mode == 'regular'
                    else 'pre' if start == 240 else 'post')
            segments.append(((midnight + timedelta(minutes=start)).timestamp(),
                             (midnight + timedelta(minutes=end)).timestamp(), name))
        result[day] = segments
    return result


def extended_bars(bars, period, segments, now, aggregate=False):
    width = int(period[:-1]) * 60
    output = {}
    pieces = {}
    for bar in bars:
        if not all(isinstance(bar.get(k), (int, float)) and isfinite(bar[k]) for k in ('open','high','low','close')):
            raise ValueError('行情包含无效数值')
        stamp = bar['time']
        end_label = bar.get('bar_label', 'start') == 'end'
        instant = stamp - int(end_label)
        local = datetime.fromtimestamp(instant, ZONES['US'])
        day = (local.date() + timedelta(days=int(local.hour >= 20))).isoformat()
        for opening, closing, name in segments.get(day, ()):
            if opening <= instant < closing:
                break
        else:
            continue
        start = opening + ((instant-opening)//width)*width if end_label or aggregate else stamp
        end = stamp if end_label and not aggregate else min(start+width, closing)
        if start > now:
            continue
        observed_end = stamp if end_label else min(stamp+3600,closing)
        key = int(start) if aggregate else stamp
        if aggregate:
            native_start=int(opening+((instant-opening)//3600)*3600)
            pieces.setdefault(key,set()).add(native_start)
        if key not in output:
            output[key] = {**bar, 'time':key, 'open_time':start, 'close_time':end,
                           'confirmed':end<=now and (not aggregate or observed_end>=end),
                           'calendar_date':str(local.date()), 'trade_date':day, 'session':name,
                           'session_date':day+':'+name}
            if aggregate:
                output[key]['bar_label'] = 'start'
        else:
            item = output[key]
            item.update(high=max(item['high'],bar['high']), low=min(item['low'],bar['low']), close=bar['close'])
            if aggregate and observed_end >= end:
                item['confirmed'] = end <= now
            for field in ('volume','turnover'):
                left, right = item.get(field), bar.get(field)
                item[field] = left+right if left is not None and right is not None else None
    if aggregate:
        complete=[]
        for key,bar in output.items():
            through=int(bar['close_time']) if bar['close_time']<=now else key+max(1,int((now-key)//3600))*3600
            if all(t in pieces[key] for t in range(key,through,3600)):
                complete.append(bar)
        return complete
    return list(output.values())


def required_extended_close(segments, now, period, mode):
    """Latest completed grid boundary in the active segment after an ingestion allowance."""
    width = int(period[:-1])*60
    for day_segments in reversed(list(segments.values())):
        for opening, closing, name in day_segments:
            if name not in (('overnight',) if mode=='all' else ('pre','post')):
                continue
            if opening <= now < closing+60:
                if now >= closing:
                    return closing
                cutoff = min(now-120,closing)
                if cutoff-opening >= width:
                    return opening+((cutoff-opening)//width)*width
                return None
    return None


def session_values(values, bars, window, period, now):
    close = window.close_for(period)
    if close is not None:
        return [v for v in values if v['confirmed'] and v['close_time']==close]
    intraday = period.endswith('m')
    if not intraday and window.mode != 'regular':
        return []
    candles = {bar['time']:bar for bar in bars}
    result = []
    for value in values:
        close = value['close_time']
        if value['confirmed']:
            if window.start < close <= window.end:
                result.append(value)
        elif window.start <= now < window.end and candles[value['time']]['open_time'] <= now < close:
            result.append(value)
    return result
