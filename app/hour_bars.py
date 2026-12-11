"""US session-aligned 2h/4h candles from the OpenD 60-minute feed."""
import os
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

ET = ZoneInfo('America/New_York')

_native_bucket = _native_aggregate = None
if os.getenv('NAS_MARKET_RUST_SESSIONS', '1') != '0':
    try:
        from nasmarket_scan_native import hour_bucket as _native_bucket, aggregate_hours as _native_aggregate
    except ImportError:
        pass


def is_us_hour(symbol, period):
    return symbol.startswith('US.') and period in {'120m', '240m'}


def hour_bucket(stamp, period, label='start'):
    if _native_bucket is not None and type(stamp) is int and -(2**63) <= stamp < 2**63 and type(period) is str:
        value = _native_bucket(stamp, period, label == 'end')
        if value is not None:
            return value
    # The native closing print at a session/bucket boundary belongs to the preceding interval.
    if label == 'end':
        stamp -= 1
    dt = datetime.fromtimestamp(stamp, ET)
    minutes = dt.hour * 60 + dt.minute
    anchor = dt.replace(hour=0, minute=0, second=0, microsecond=0)
    if minutes < 240:
        anchor = (anchor - timedelta(days=1)).replace(hour=20)
    elif minutes < 570:
        anchor = anchor.replace(hour=4)
    elif minutes < 960:
        anchor = anchor.replace(hour=9, minute=30)
    elif minutes < 1200:
        anchor = anchor.replace(hour=16)
    else:
        anchor = anchor.replace(hour=20)
    duration = int(period[:-1]) * 60
    start = int(anchor.timestamp())
    return start + (int(stamp) - start) // duration * duration


def aggregate_hours(bars, period, label='start'):
    if _native_aggregate is not None and type(bars) is list and type(period) is str:
        values = _native_aggregate(bars, period, label == 'end')
        if values is not None:
            return values
    result = {}
    # A push corrects the same source bar, rather than adding its volume again.
    unique = {bar['time']: bar for bar in bars}
    for stamp, bar in sorted(unique.items()):
        bucket = hour_bucket(stamp, period, label)
        if bucket not in result:
            result[bucket] = {k: bar[k] for k in ('open', 'high', 'low', 'close', 'volume', 'turnover')}
            result[bucket]['time'] = bucket
        else:
            item = result[bucket]
            item.update(high=max(item['high'], bar['high']), low=min(item['low'], bar['low']),
                        close=bar['close'])
            for field in ('volume', 'turnover'):
                left, right = item[field], bar[field]
                item[field] = None if left is None or right is None else left + right
    return list(result.values())
