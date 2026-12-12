"""SixPulse from the user's Mai formula; explicit startup/missing-data rules.

SMA(X,N,1) is recursive with the first valid observation as seed. MA/HHV/
LLV require a full window. Undefined ratios stay None, never bearish signals.
This is a formula port, not a general Mai interpreter or verified moomoo clone.
"""
import sys
from nasmarket_scan_native import (
    calculate_sixpulse as _calculate, sixpulse_settings as signal_settings,
    sixpulse_signal_values as signal_values, sixpulse_smooth as smooth, sixpulse_ratio,
)

from .indicator_math import ADVANCED_DEFAULTS

DEFAULTS = ADVANCED_DEFAULTS['SIXPULSE']
ROWS = ('MACD', 'KDJ', 'RSI', 'LWR', 'BBI', 'MTM')


def ratio(a, b, scale=100):
    return sixpulse_ratio(a, b, scale)


def calculate_sixpulse(bars, p):
    return _calculate(bars, p, sys.version_info >= (3, 12))
