"""Report-only evidence from completed OHLCV and alternating stroke anchors."""
from datetime import datetime
from statistics import median
from zoneinfo import ZoneInfo
from itertools import accumulate
from typing import NamedTuple


# Same inclusion and alternating-fractal rules as the V1 and native drawing engines.
# Reports need the entire chain, whereas the drawing API returns the last seven.
class ChanBar(NamedTuple):
    high: float
    low: float
    high_index: int
    low_index: int


def chan_bars(bars):
    merged = []
    direction = 0
    for index, row in enumerate(bars):
        high, low = row[2:4]
        candle = ChanBar(high, low, index, index)
        if merged:
            last = merged[-1]
            if high > last.high and low > last.low:
                direction = 1
            elif high < last.high and low < last.low:
                direction = -1
            else:
                # At the left edge wait for a directional pair before merging.
                if direction:
                    use_high = direction * (high - last.high) > 0
                    use_low = direction * (low - last.low) > 0
                    candle = ChanBar(high if use_high else last.high, low if use_low else last.low,
                                     index if use_high else last.high_index, index if use_low else last.low_index)
                merged[-1] = candle
                continue
        merged.append(candle)
    return merged


try:
    import nasmarket_scan_native as _native
except ImportError:  # Standalone reference tests on non-Linux development hosts.
    _native = None


def report_anchors(bars):
    if _native:
        chain = _native.history_anchors(bars)
        if chain is not None:
            return chain
    return _reference_anchors(bars)


def _reference_anchors(bars):
    candles = chan_bars(bars)
    # For each fractal, keep the longest valid chain ending there. For competing
    # same-kind endpoints, total travel favors the more extreme price.
    paths = []
    for i in range(1, len(candles) - 1):
        left, center, right = candles[i-1:i+2]
        top = center.high > max(left.high, right.high) and center.low > max(left.low, right.low)
        bottom = center.low < min(left.low, right.low) and center.high < min(left.high, right.high)
        if not (top or bottom):
            continue
        anchor = (center.high_index, 2) if top else (center.low_index, 3)
        chain, travel = [anchor], 0
        # Entry d covers [i-d, i]. Reuse the extrema for all candidate starts.
        window = candles[:i+1]
        highs = list(accumulate((c.high for c in reversed(window)), max))
        lows = list(accumulate((c.low for c in reversed(window)), min))
        for j, prev_top, previous, distance in paths:
            if top == prev_top or i - j < 4:
                continue
            peak, trough = (center, candles[j]) if top else (candles[j], center)
            if (peak.low <= trough.low or peak.high <= trough.high or
                    peak.high < highs[i-j] or trough.low > lows[i-j]):
                continue
            candidate_distance = distance + peak.high - trough.low
            if (len(previous) + 1, candidate_distance) > (len(chain), travel):
                chain, travel = previous + [anchor], candidate_distance
        paths.append((i, top, chain, travel))
    if not paths:
        return []
    _, _, chain, _ = max(paths, key=lambda p: (len(p[2]), p[3], p[0]))
    return chain



class ReportContext:
    """Decorate a single native report without changing shared agent state."""
    def __init__(self, host):
        self.host = host
        self.primary = None

    def __getattr__(self, name):
        return getattr(self.host, name)

    def sample(self, body, period, limit):
        frame = self.host.sample(body, period, limit)
        if period == body.period and hasattr(self.host, 'stroke_analysis') and frame.get('bars'):
            self.primary = self.host.stroke_analysis(body, frame)['structure']
            frame['structure'] = self.primary
            return frame
        bars = self.host.confirmed_bars(frame)
        zone = 'America/New_York' if body.symbol.startswith('US.') else 'Asia/Shanghai'
        frame['structure'] = structure_evidence(bars, report_anchors(bars), frame, zone)
        if period == body.period:
            self.primary = frame['structure']
        return frame


def volume_state(bars, period, zone):
    def session(row):
        if period in ('1d', '1w', '1mo'):
            return '整期'
        try:
            local = datetime.fromtimestamp(row[0], zone)
        except (ValueError, OverflowError, OSError):
            return '未知'
        minute = local.hour * 60 + local.minute
        if 570 <= minute < (960 if zone.key == 'America/New_York' else 901):
            return '常规'
        return '盘前' if 240 <= minute < 570 else '盘后' if 960 <= minute < 1200 else '夜盘'

    def measure(i):
        t, o, h, l, c, v = bars[i]
        group = session(bars[i])
        sample = [r[5] for r in bars[max(0, i-40):i] if session(r) == group and r[5] is not None][-20:]
        out = dict(time=t, session=group, volume=v, samples=len(sample), state='样本不足')
        if v is None or len(sample) < 5 or not median(sample):
            return out
        base = median(sample)
        ratio = v / base
        body = abs(c-o)/(h-l) if h > l else 0
        edge = (c-l)/(h-l) if h > l else .5
        state = '中性'
        if _native:
            state = _native.volume_signal(v, base, body, edge, c-o)
        elif v == 0:
            state = '无成交'
        elif ratio >= 1.5 and (body <= .35 or .3 <= edge <= .7):
            state = '放量分歧'
        elif ratio >= 1 and body >= .6 and (edge >= .8 and c > o or edge <= .2 and c < o):
            state = '看多一致' if c > o else '看空一致'
        elif ratio <= .65:
            state = '缩量观望'
        return dict(out, state=state, median=base, multiple=round(ratio, 2),
                    body=round(body, 3), close_position=round(edge, 3))

    recent = [measure(i) for i in range(max(0, len(bars)-4), len(bars))]
    return recent


def centers(prices):
    if _native:
        return [dict(start=i, end=j, low=lo, high=hi) for i,j,lo,hi in _native.chan_zones(prices)]
    return _reference_centers(prices)


def _reference_centers(prices):
    # Keep the original overlap fixed while subsequent strokes intersect it.
    zones = []
    i = 0
    while i+3 < len(prices):
        legs = list(zip(prices[i:i+3], prices[i+1:i+4]))
        lo, hi = max(map(min, legs)), min(map(max, legs))
        if lo >= hi:
            i += 1
            continue
        j = i+3
        while j+1 < len(prices) and min(prices[j:j+2]) <= hi and max(prices[j:j+2]) >= lo:
            j += 1
        zones.append(dict(start=i, end=j, low=lo, high=hi))
        i = j
    return zones


def momentum(bars):
    try:
        from nasmarket_scan_native import chan_momentum
    except ImportError:
        return _reference_momentum(bars)
    return chan_momentum([r[4] for r in bars])


def _reference_momentum(bars):
    fast = slow = bars[0][4]
    signal = 0
    hist = []
    for row in bars:
        fast += 2/13*(row[4]-fast)
        slow += 2/27*(row[4]-slow)
        signal += .2*(fast-slow-signal)
        hist.append(fast-slow-signal)
    return hist


def candidates(prices, zones, indices, hist):
    if not _native:
        return _reference_candidates(prices, zones, indices, hist)
    bounds = [(z['start'],z['end'],z['low'],z['high']) for z in zones]
    return [dict(index=i,kind=kind,**(dict(area_ratio=round(ratio,3)) if ratio is not None
                                      else dict(boundary=boundary)))
            for i,kind,ratio,boundary in _native.chan_signals(prices,bounds,indices,hist)]


def _reference_candidates(prices, zones, indices, hist):
    result = []
    for n, z in enumerate(zones):
        j = z['end']
        for sign, label in [(1, '买'), (-1, '卖')]:
            p = [sign*x for x in prices]
            top = max(sign*z['low'], sign*z['high'])
            bottom = min(sign*z['low'], sign*z['high'])
            if j+1 < len(p) and p[j] > top and top < p[j+1] < p[j]:
                result.append(dict(index=j+1, kind='三'+label, boundary=sign*top))
            # First point requires two separated centers and weaker directional MACD area.
            if not n:
                continue
            prev = zones[n-1]
            if min(sign*prev['low'], sign*prev['high']) <= top:
                continue

            def area(k):
                return sum(max(0, -sign*x) for x in hist[indices[k-1]+1:indices[k]+1])

            for k in range(z['start']+3, j+1):
                if indices[k-3] < 26 or p[k] >= min(bottom, p[k-1], p[k-2]):
                    continue
                a, b = area(k-2), area(k)
                if 0 < b < a:
                    result.append(dict(index=k, kind='一'+label, area_ratio=round(b/a, 3)))
                    if k+2 < len(p) and p[k] < p[k+2] < p[k+1]:
                        result.append(dict(index=k+2, kind='二'+label, boundary=prices[k]))
    return sorted(result, key=lambda item: item['index'])


def visible_structure(prices, points, count):
    """Keep historical momentum context but draw only the latest local overlap."""
    offset = len(prices) - count
    visible = prices[offset:]
    zones = []
    local = {}
    try:
        from nasmarket_scan_native import overlaps
    except ImportError:
        return _reference_visible(visible, points, offset)
    for i, lo, hi, side in overlaps(visible):
        zones = [dict(start=i, end=i+3, low=lo, high=hi)]
        if side:
            kind = '三买' if side > 0 else '三卖'
            local[i+5, kind] = dict(index=i+5, kind=kind, boundary=hi if side > 0 else lo,
                                    source_start=i, source_end=i+3, departure=i+4)
    return _merge_visible(points, offset, local, zones)


def _reference_visible(visible, points, offset):
    count, zones, local = len(visible), [], {}
    for i in range(count - 3):
        legs = visible[i:i+4]
        overlap = centers(legs)
        if not overlap:
            continue
        z = overlap[0]
        zones = [dict(z, start=i, end=i+3)]
        # Departure and first retest must both follow the completed triple.
        if i+5 >= count:
            continue
        departure, retest = visible[i+4:i+6]
        if departure > retest > z['high']:
            kind, boundary = '三买', z['high']
        elif departure < retest < z['low']:
            kind, boundary = '三卖', z['low']
        else:
            continue
        local[i+5, kind] = dict(index=i+5, kind=kind, boundary=boundary,
                                source_start=i, source_end=i+3, departure=i+4)
    return _merge_visible(points, offset, local, zones)


def _merge_visible(points, offset, local, zones):
    for point in points:
        index = point['index'] - offset
        if index >= 0:
            local.setdefault((index, point['kind']), dict(point, index=index))
    return zones, sorted(local.values(), key=lambda row: row['index'])


def _assess(bars, indices, prices, zones, points, offset, stale):
    wicks = [(int(row[0]), row[2], row[3]) for row in bars]
    active, observations = [], []
    for point in points:
        i = point['index'] + offset
        buy = point['kind'].endswith('买')
        third = point['kind'].startswith('三')
        level = point.get('boundary', prices[i])
        source = None
        if third:
            if 'source_start' in point:
                start = point['source_start'] + offset
                source = centers(prices[start:start+4])[0]
                source = dict(source, start=start)
            else:
                source = next((z for z in zones if z['end']+1 == i and
                               z['high' if buy else 'low'] == level), None)
            if source and source['start']+3 < i-1:
                a = source['start']
                point['basis'] = dict(low=source['low'], high=source['high'],
                                     start=wicks[indices[a]][0], end=wicks[indices[a+3]][0])
                point['exit_price'] = prices[i-1]
        valid = not third or 'basis' in point
        opposite = i+1 < len(prices)
        if _native:
            state, when = _native.signal_state(wicks,indices[i],buy,level,opposite,stale,valid)
        else:
            when = next((t for t,h,l in wicks[indices[i]+1:] if (l<=level if buy else h>=level)),None)
            state = ('unverified' if not valid else 'invalid' if when else 'stale' if stale
                     else 'candidate' if opposite else 'pending')
        point.update(state=state, invalidation=level)
        if state == 'invalid':
            point['invalid_at'] = when
        if opposite:
            point['opposite_time'] = wicks[indices[i+1]][0]
        (active if state=='candidate' else observations).append(point)
    return active, observations


def structure_evidence(bars, anchors, frame, timezone, visible_count=None):
    if not bars:
        return {}
    indices = [i for i, _ in anchors]
    prices = [bars[i][col] for i, col in anchors]
    zones = centers(prices)
    points = candidates(prices, zones, indices, momentum(bars))
    historical = zones
    offset = 0
    if visible_count is not None:
        offset = len(indices)-visible_count
        zones, points = visible_structure(prices, points, visible_count)
    points, observations = _assess(bars, indices, prices, historical, points, offset, frame.get('stale', False))
    indices, prices = indices[offset:], prices[offset:]
    for z in zones:
        swings = prices[z['start']:z['end']+1]
        z.update(range_low=min(swings), range_high=max(swings))
    evidence = dict(period=frame['period'], stale=frame.get('stale', False),
                    as_of=bars[-1][0], close=bars[-1][4],
                    strokes=[[bars[i][0], price] for i, price in zip(indices, prices)],
                    platforms=zones, candidates=points, observations=observations,
                    volume=volume_state(bars, frame['period'], ZoneInfo(timezone)))
    if zones and not evidence['stale']:
        z = zones[-1]
        lo, hi = z['low'], z['high']
        evidence['paths'] = [
            dict(name='向上延续', trigger=f'放量站上 {hi:g}，回踩守住', invalid=f'收回 {hi:g} 下方'),
            dict(name='平台震荡', trigger=f'回到参考中枢 {lo:g} – {hi:g}，量能回落', invalid='放量突破中枢任一边界'),
            dict(name='向下延续', trigger=f'放量跌破 {lo:g}，反抽受阻', invalid=f'收回 {lo:g} 上方')]
    return evidence
