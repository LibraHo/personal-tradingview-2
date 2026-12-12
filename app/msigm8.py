"""MSIGM8: Mai MACD SHORT formula. Signals use past/current bars only.

DRAWLINE starts at the preceding pivot candle, once the turn is known.
BUY/SELL preserve the unfiltered *_TRIGGER outputs in the supplied formula.
"""
from nasmarket_scan_native import msigm8_histogram, msigm8_series
from .indicator_math import native_msigm8

DEFAULTS = dict(fast=12, slow=26, signal=9, validBars=8, bufferRate=.0003)


def signals_from_histogram(bars, histogram, valid_bars, buffer_rate):
    return msigm8_histogram(bars, histogram, valid_bars, buffer_rate, native_msigm8)


def calculate_msigm8(bars, p):
    return msigm8_series(bars, p, native_msigm8)
