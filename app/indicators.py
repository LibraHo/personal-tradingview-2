from __future__ import annotations
import math
from .indicator_math import smooth, native_macd, native_rsi, native_directional
import json
import os
import sys
from pathlib import Path
from .market_data import ADJUSTMENTS
from .extra_indicators import calculate_extra
from .advanced_indicators import calculate_advanced
from .tdx_indicators import calculate_tdx


INPUTS = json.loads(Path(__file__).with_name('indicator_inputs.json').read_text(encoding='utf8'))
FIELD_NAMES = {'volume': '成交量（股）', 'turnover': '成交额', 'chip_winner_95': '逐根历史 WINNER(0.95×收盘价)', 'chip_cost_85': '逐根历史 COST(85)'}

_native_bbi = _native_vwap = _native_sma = _native_bollinger = None
if (os.getenv('NAS_MARKET_RUST_SMA') == '1'
        and sys.implementation.name == 'cpython'
        and sys.version_info[:2] in ((3, 11), (3, 12))):
    try:
        from nasmarket_scan_native import bbi as _native_bbi, vwap as _native_vwap
        from nasmarket_scan_native import sma as _native_sma, bollinger as _native_bollinger
    except ImportError:
        pass


def check_inputs(bars, name, fields=None):
    spec = INPUTS.get(name, {})
    if spec.get('providers') and any(b.get('provider') not in spec['providers'] for b in bars):
        raise ValueError(f"{name} 需要行情源 " + '、'.join(spec['providers']))
    if spec.get('adjustment') and any(b.get('adjustment', 'none') != spec['adjustment'] for b in bars):
        raise ValueError(f"{name} 需要{ADJUSTMENTS[spec['adjustment']]}价格")
    for field in spec.get('fields', ()) if fields is None else fields:
        values = (b.get(field) if field in ('volume','turnover') else b.get('fields', {}).get(field) for b in bars)
        count = sum(not isinstance(v, (int, float)) or not math.isfinite(v) for v in values)
        if count:
            raise ValueError(f'{name} 所需的{FIELD_NAMES.get(field, field)}缺失，影响 {count} 根 K 线')



def sma(values, n):
    if _native_sma is not None and type(values) is list and type(n) is int and 0 < n <= len(values):
        result = _native_sma(values, n, sys.version_info[:2] == (3, 12))
        if result is not None:
            return result
    return _python_sma(values, n)


def _python_sma(values, n):
    out = [None] * len(values)
    for i in range(n - 1, len(values)):
        section = values[i - n + 1:i + 1]
        if all(v is not None for v in section):
            out[i] = sum(section) / n
    return out


def ema(values, n):
    native = smooth(values, n, 'weighted')
    if native is not None:
        return native
    out = []
    last = None
    alpha = 2 / (n + 1)
    for value in values:
        if value is None:
            out.append(None)
            continue
        last = value if last is None else alpha * value + (1 - alpha) * last
        out.append(last)
    return out


def calculate(bars, name, params=None, reset='session'):
    if params is not None and not isinstance(params, dict):
        raise ValueError('指标参数须为对象')
    p = params or {}
    # TDX graphs propagate absent turnover as gaps in their output.
    check_inputs(bars, name, [f for f in INPUTS.get(name, {}).get('fields', ()) if f != 'turnover'])
    tdx = calculate_tdx(bars, name, p)
    if tdx is not None:
        return tdx
    advanced = calculate_advanced(bars, name, p)
    if advanced is not None:
        return advanced
    extra = calculate_extra(bars, name, p)
    if extra is not None:
        return extra
    close = [b['close'] for b in bars]
    high = [b['high'] for b in bars]
    low = [b['low'] for b in bars]
    volume = [b['volume'] for b in bars]
    n = max(1, int(p.get('period', 14)))
    if name in ('EMA', 'SMA'):
        calc = ema if name == 'EMA' else sma
        if 'periods' not in p and 'period' not in p:
            p = dict(p, periods=[5,10,20])
        if 'periods' not in p:
            return {'main': calc(close, n)}
        periods = p['periods']
        if not isinstance(periods,list) or not 1 <= len(periods) <= 12 or any(type(x) is not int or not 1 <= x <= 2000 for x in periods):
            raise ValueError('均线周期须为 1–2000 的整数，最多 12 条')
        label = 'EMA' if name == 'EMA' else 'MA'
        return {f'{label}{period}':calc(close,period) for period in dict.fromkeys(periods)}
    if name == 'BBI':
        periods = [max(1, int(x)) for x in p.get('periods', [3, 6, 12, 24])]
        if _native_bbi is not None and all(x < 2**53 for x in periods):
            result = _native_bbi(close, periods, sys.version_info[:2] == (3, 12))
            if result is not None:
                return {'main': result}
        parts = [sma(close, x) for x in periods]
        return {'main': [sum(x[i] for x in parts) / len(parts) if all(x[i] is not None for x in parts) else None for i in range(len(bars))]}
    if name == 'MACD':
        fast, slow, signal = (max(1, int(p.get(k, d))) for k, d in [('fast', 12), ('slow', 26), ('signal', 9)])
        if native_macd is not None and max(fast, slow, signal) < 2**53:
            result = native_macd(close, fast, slow, signal)
            if result is not None:
                return result
        a, b = ema(close, fast), ema(close, slow)
        dif = [x - y for x, y in zip(a, b)]
        dea = ema(dif, signal)
        return {'macd': dif, 'signal': dea, 'hist': [x - y for x, y in zip(dif, dea)]}
    if name == 'RSI':
        if native_rsi is not None and n < 2**53:
            result = native_rsi(close, n)
            if result is not None:
                return {'main': result}
        gains = [0] + [max(close[i] - close[i - 1], 0) for i in range(1, len(close))]
        losses = [0] + [max(close[i - 1] - close[i], 0) for i in range(1, len(close))]
        ag, al = ema(gains, n), ema(losses, n)
        return {'main': [100 if l == 0 else 100 - 100 / (1 + g / l) for g, l in zip(ag, al)]}
    if name == 'BOLL':
        if _native_bollinger is not None and n < 2**53 and type(p.get('stddev', 2)) in (int, float):
            result = _native_bollinger(close, n, float(p.get('stddev', 2)), sys.version_info[:2] == (3, 12))
            if result is not None:
                return result
        mid = sma(close, n)
        scale = float(p.get('stddev', 2))
        sd = [None if i < n - 1 else math.sqrt(sum((v - mid[i]) ** 2 for v in close[i-n+1:i+1]) / n) for i in range(len(close))]
        return {'mid': mid, 'upper': [None if m is None else m + scale*s for m,s in zip(mid,sd)], 'lower': [None if m is None else m - scale*s for m,s in zip(mid,sd)]}
    if name in ('ATR', 'DMI'):
        if type(bars) is list and native_directional is not None and n < 2**53:
            multiplier = float(p.get('multiplier', 2)) if name == 'ATR' else 0.0
            result = native_directional(bars, name == 'DMI', n, multiplier)
            if result is not None:
                return result
        tr = [high[0] - low[0]] if bars else []
        plus, minus = [0], [0]
        for i in range(1, len(bars)):
            tr.append(max(high[i]-low[i], abs(high[i]-close[i-1]), abs(low[i]-close[i-1])))
            up, down = high[i]-high[i-1], low[i-1]-low[i]
            plus.append(up if up > down and up > 0 else 0)
            minus.append(down if down > up and down > 0 else 0)
        atr = ema(tr, n)
        if name == 'ATR':
            multiplier = float(p.get('multiplier', 2))
            return {'main': atr, 'stop_long': [c-multiplier*a for c,a in zip(close,atr)], 'stop_short': [c+multiplier*a for c,a in zip(close,atr)]}
        ep, em = ema(plus,n), ema(minus,n)
        pdi = [100*x/a if a else 0 for x,a in zip(ep,atr)]
        mdi = [100*x/a if a else 0 for x,a in zip(em,atr)]
        dx = [100*abs(x-y)/(x+y) if x+y else 0 for x,y in zip(pdi,mdi)]
        return {'plus_di': pdi, 'minus_di': mdi, 'adx': ema(dx,n)}
    if name == 'VWAP':
        if _native_vwap is not None and type(bars) is list and all(type(bar) is dict for bar in bars):
            field = 'trade_date' if reset == 'day' else 'session_date'
            keys = [bar.get(field) for bar in bars] if reset != 'never' else []
            if all(type(key) in (str, type(None)) for key in keys):
                resets = bytes(key != (keys[i-1] if i else None) for i, key in enumerate(keys)) if keys else bytes(len(bars))
                result = _native_vwap(bars, resets)
                if result is not None:
                    return {'main': result}
        result, pv, vol, previous = [], 0, 0, None
        for bar in bars:
            key = bar.get('trade_date') if reset == 'day' else bar.get('session_date')
            if reset != 'never' and key != previous:
                pv = vol = 0
            previous = key
            pv += ((bar['high'] + bar['low'] + bar['close']) / 3) * bar['volume']
            vol += bar['volume']
            result.append(pv / vol if vol else None)
        return {'main': result}
    if name == 'VOLUME':
        return {'volume': volume, 'average': sma(volume, n)}
    raise ValueError(f'Unsupported indicator: {name}')
