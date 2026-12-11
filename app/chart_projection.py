"""Exchange-session timestamps for the empty chart grid to the right of the last candle."""
from datetime import date, datetime, time, timedelta
from zoneinfo import ZoneInfo
import os

_native_grid = None
if os.getenv('NAS_MARKET_RUST_SESSIONS', '1') != '0':
    try:
        from nasmarket_scan_native import chart_grid as _native_grid
    except ImportError:
        pass


def chart_grid(days, market, period, mode, label, anchor):
    if _native_grid is not None and type(days) is dict and type(anchor) is date:
        times = _native_grid(days, market, period, mode, label, anchor.isoformat())
        if times is not None:
            return times
    zone = ZoneInfo('America/New_York' if market == 'US' else 'Asia/Shanghai')
    intraday = period.endswith('m') and not (market == 'CN' and period == '240m')
    times = []
    last_group = None
    for iso, kind in sorted(days.items()):
        day = date.fromisoformat(iso)
        if day < anchor or kind not in ('WHOLE', 'MORNING', 'AFTERNOON'):
            continue
        if not intraday:
            group = (day.isocalendar()[:2] if period == '1w' else
                     (day.year, day.month) if period == '1mo' else day)
            anchor_group = (anchor.isocalendar()[:2] if period == '1w' else
                            (anchor.year, anchor.month) if period == '1mo' else anchor)
            if group != anchor_group and group != last_group:
                times.append(int(datetime.combine(day, time.min, zone).timestamp()))
            last_group = group
            continue

        midnight = datetime.combine(day, time.min, zone)
        if market == 'CN':
            spans = [(570, 690)] if kind == 'MORNING' else [(780, 900)] if kind == 'AFTERNOON' else [(570, 690), (780, 900)]
        else:
            close = 780 if kind == 'MORNING' else 960
            spans = [(570, close)]
            if mode in ('all', 'extended'):
                spans = [(240, 570), *spans, (close, 1200)]
            if mode == 'all':
                spans.insert(0, (-240, 240))
        width = int(period[:-1])
        for opening, closing in spans:
            start = int((midnight + timedelta(minutes=opening)).timestamp())
            stop = int((midnight + timedelta(minutes=closing)).timestamp())
            times.extend(min(stamp + width * 60, stop) if label == 'end' else stamp
                         for stamp in range(start, stop, width * 60))
        # Keep the full anchor session plus at least one screen of future slots.
        if len(times) >= 2400:
            break
    return times
