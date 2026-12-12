"""Common indicators, explicitly seeded and based only on past/current OHLCV."""
import sys
from nasmarket_scan_native import (
    advanced_parameters, advanced_average, advanced_wma as wma,
    advanced_rsi, advanced_atr, advanced_kdj_signals as kdj_candle_signals, advanced_nine, advanced_scalar_lines,
)
from .indicator_math import native_advanced, smooth, native_aroon, native_nine_turn
from .sixpulse import DEFAULTS as SIXPULSE_DEFAULTS, calculate_sixpulse, signal_settings, signal_values
from .msigm8 import DEFAULTS as MSIGM8_DEFAULTS, calculate_msigm8

DEFAULTS = {
    'NINE': {}, 'MSIGM8': MSIGM8_DEFAULTS,
    'SIXPULSE': SIXPULSE_DEFAULTS, 'SIXPULSE_SIGNAL': SIXPULSE_DEFAULTS,
    'KDJ': dict(period=9, smoothK=3, smoothD=3), 'MFI': dict(period=14),
    'KC': dict(period=20, atrPeriod=10, multiplier=2), 'SUPERTREND': dict(period=10, multiplier=3),
    'SAR': dict(start=.02, increment=.02, maximum=.2),
    'STOCHRSI': dict(rsiPeriod=14, period=14, smoothK=3, smoothD=3),
    'EXPMA': dict(fast=12, slow=50),
    'HMA': dict(period=21), 'DEMA': dict(period=20), 'TEMA': dict(period=20),
    'TRIX': dict(period=15, signal=9), 'PPO': dict(fast=12, slow=26, signal=9),
    'AO': dict(fast=5, slow=34), 'BIAS': dict(period=6), 'ADL': {},
    'CHO': dict(fast=3, slow=10), 'PVT': {}, 'BOP': {},
    'BBW': dict(period=20, stddev=2), 'BBP': dict(period=20, stddev=2), 'AROON': dict(period=25),
}

DEFAULTS['KDJ_CANDLE'] = DEFAULTS['KDJ']
_NATIVE_FIELDS = ('period', 'fast', 'slow', 'signal', 'smoothK', 'smoothD', 'rsiPeriod',
                  'atrPeriod', 'multiplier', 'stddev', 'start', 'increment', 'maximum')


def parameters(name, inputs):
    return advanced_parameters(name, inputs, DEFAULTS, signal_settings)


def ema(values, n):
    return advanced_average(values, n, 'delta', smooth)


def rma(values, n):
    return advanced_average(values, n, 'rma', smooth)


def rsi(close, n):
    return advanced_rsi(close, n, rma)


def atr(bars, n):
    return advanced_atr(bars, n, rma)


def calculate_advanced(bars, name, inputs):
    p = parameters(name, inputs)
    if p is None:
        return None
    if name == 'NINE':
        return advanced_nine(bars, native_nine_turn)
    if name == 'MSIGM8':
        return calculate_msigm8(bars, p)
    if name in ('SIXPULSE', 'SIXPULSE_SIGNAL'):
        values = calculate_sixpulse(bars, p)
        return signal_values(values, inputs) if name == 'SIXPULSE_SIGNAL' else values
    if native_advanced is not None and type(bars) is list and name != 'AROON':
        lines = native_advanced(bars, name, [p.get(key, 1) for key in _NATIVE_FIELDS], sys.version_info >= (3, 12))
        if lines is not None:
            if name == 'EXPMA':
                return {f'EMA{p[key]}': lines[key] for key in ('fast', 'slow')}
            return lines
    return advanced_scalar_lines(sys.modules[__name__], bars, name, p)
