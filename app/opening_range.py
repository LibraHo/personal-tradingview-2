"""Confirmed regular-session opening-five-minute range, independent of chart period."""
import math
import os
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo


try:
    from nasmarket_scan_native import opening_bar as _native_bar, opening_times as _native_times
except ImportError:
    _native_bar = _native_times = None


def range_times(symbol, day):
    if _native_times is not None and type(symbol) is str and type(day) is str:
        times = _native_times(symbol.startswith('US.'), day)
        if times is not None:
            opening, confirmed, close, end = times
            return dict(date=day, open_at=opening, confirmed_at=confirmed, regular_end=close, day_end=end)
    zone=ZoneInfo('America/New_York' if symbol.startswith('US.') else 'Asia/Shanghai')
    midnight=datetime.strptime(day,'%Y-%m-%d').replace(tzinfo=zone)
    return {'date':day, 'open_at':int(midnight.replace(hour=9,minute=30).timestamp()),
            'confirmed_at':int(midnight.replace(hour=9,minute=35).timestamp()),
            'regular_end':int(midnight.replace(hour=16 if symbol.startswith('US.') else 15).timestamp()),
            'day_end':int((midnight+timedelta(days=1)).timestamp())-1}


def select_opening_range(rows, symbol, times, label=None):
    # Verified on the deployed OpenD: both CN and US first 5m bars are labelled 09:35.
    # Keep start-labelled installations configurable rather than guessing a later bar.
    label=label or os.getenv('OPENING_RANGE_BAR_LABEL','end')
    if _native_bar is not None and type(label) is str and type(symbol) is str and type(times) is dict:
        return _native_bar(rows, symbol, times, label)
    if label not in {'start','end'}:
        raise ValueError('OPENING_RANGE_BAR_LABEL 须为 start 或 end')
    stamp=times['open_at'] if label=='start' else times['confirmed_at']
    row=next((row for row in rows if row['time']==stamp),None)
    if not row:return None
    high,low=float(row['high']),float(row['low'])
    if not math.isfinite(high) or not math.isfinite(low) or low<=0 or high<low:
        raise ValueError('开盘5分钟行情价格无效')
    return {**times,'symbol':symbol,'high':high,'low':low,'source_time':stamp,'status':'ready'}
