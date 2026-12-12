"""Common indicators, explicitly seeded and based only on past/current OHLCV."""
import sys
from nasmarket_scan_native import (
    advanced_parameters, advanced_average, advanced_wma as wma,
    advanced_rsi, advanced_atr, advanced_kdj_signals as kdj_candle_signals, calculate_advanced as _calculate,
)
from .indicator_math import ADVANCED_DEFAULTS as DEFAULTS, native_advanced, smooth, native_aroon, native_nine_turn
from .sixpulse import signal_settings
from .msigm8 import calculate_msigm8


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
    return _calculate(sys.modules[__name__], bars, name, inputs, sys.version_info >= (3, 12))
