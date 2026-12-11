"""MACD wave events with the same confirmation bars as web/src/macdStructure.ts."""
import math
import os

_native_events = None
if os.getenv('NAS_MARKET_RUST_SMA') == '1':
    try:
        from nasmarket_scan_native import macd_wave_events as _native_events
    except ImportError:
        pass

STRUCTURE_LINES = ('顶部钝化', '底部钝化', '顶部结构', '底部结构', '顶部钝化消失', '底部钝化消失')


def two_digits(value):
    if not value:
        return 0
    step = 10 ** (math.floor(math.log10(abs(value))) - 1)
    return math.copysign(math.floor(abs(value) / step + 1e-10) * step, value)


def structure_lines(bars, dif, hist):
    output = {name: [0] * len(bars) for name in STRUCTURE_LINES}
    if _native_events is not None and all(type(data) is list for data in (bars, dif, hist)):
        events = _native_events(bars, dif, hist, two_digits)
        if events is not None:
            for index, side, kind in events:
                output[STRUCTURE_LINES[2*kind+side]][index] = 1
            return output
    references = {1: [], -1: []}
    pending = {}
    side = None
    previous = None
    first = True
    for i, (bar, d, h) in enumerate(zip(bars, dif, hist)):
        close = bar['close']
        if any(v is None or not math.isfinite(v) for v in (close, d, h)):
            side, previous, first = None, None, True
            references = {1: [], -1: []}
            pending.clear()
            continue
        value = two_digits(d)
        direction = 1 if h > 0 else -1 if h < 0 else side
        if direction is None:
            previous = value
            continue
        price, level = direction * close, direction * value
        if direction != side:
            if side is not None:
                if not first:
                    references[side] = [(peak_price, peak_dif), *references[side][:1]]
                first = False
            side = direction
            peak_price, peak_dif, length, formed = price, level, 0, False
        peak_price = max(price, peak_price)
        peak_dif = max(level, peak_dif)
        length += int(h != 0)
        resumed = previous is not None and level > side * previous
        was_pending = side in pending
        if length >= 2 and (not formed or resumed):
            for ref_price, ref_dif in references[side]:
                # Compare an older wave only after clearing the nearer price extreme.
                if price <= ref_price:
                    break
                if peak_dif <= ref_dif:
                    pending[side] = max(pending.get(side, -math.inf), ref_dif)
        if not was_pending and side in pending:
            output['顶部钝化' if side == 1 else '底部钝化'][i] = 1
            formed = False
        for polarity, prefix in ((1, '顶部'), (-1, '底部')):
            if polarity not in pending or previous is None or (polarity == side and not was_pending):
                continue
            cleared = polarity * value > pending[polarity]
            if cleared or polarity * value < polarity * previous:
                output[prefix + ('钝化消失' if cleared else '结构')][i] = 1
                if polarity == side:
                    formed = not cleared
                del pending[polarity]
        # Expire an unconfirmed candidate when its histogram wave ends.
        if -side in pending:
            output['顶部钝化消失' if side == -1 else '底部钝化消失'][i] = 1
            del pending[-side]
        previous = value
    return output


DIVERGENCE_LINES = ('顶背离', '底背离')


def divergence_lines(bars, dif):
    output = {line: [0] * len(bars) for line in DIVERGENCE_LINES}
    if _native_events is not None and type(bars) is list and type(dif) is list:
        events = _native_events(bars, dif)
        if events is not None:
            for index, side, _ in events:
                output[DIVERGENCE_LINES[side]][index] = 1
            return output
    previous = {}
    valid = 0
    for index, (bar, value) in enumerate(zip(bars, dif)):
        if any(v is None or not math.isfinite(v) for v in (bar['high'], bar['low'], value)):
            previous.clear()
            valid = 0
            continue
        valid += 1
        if valid < 5:
            continue
        pivot = index - 2
        neighbors = (pivot-2, pivot-1, pivot+1, pivot+2)
        for name, key, sign in (('顶背离','high',1), ('底背离','low',-1)):
            price, level = sign * bars[pivot][key], sign * dif[pivot]
            if all(price > sign*bars[n][key] and level > sign*dif[n] for n in neighbors):
                ref = previous.get(name)
                if ref and price > ref[0] and level < ref[1]:
                    output[name][index] = 1
                previous[name] = price, level
    return output
