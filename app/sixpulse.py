"""SixPulse from the user's Mai formula; explicit startup/missing-data rules.

SMA(X,N,1) is recursive with the first valid observation as seed. MA/HHV/
LLV require a full window. Undefined ratios stay None, never bearish signals.
This is a formula port, not a general Mai interpreter or verified moomoo clone.
"""
import sys
from nasmarket_scan_native import (
    sixpulse_lines, sixpulse_scalar, sixpulse_settings as signal_settings,
    sixpulse_signal_values as signal_values, sixpulse_smooth as smooth, sixpulse_ratio,
)

DEFAULTS = dict(fast=8, slow=13, signal=5, kdjPeriod=8, smoothK=3,
                smoothD=3, rsiFast=5, rsiSlow=13, lwrPeriod=13,
                lwrSmooth1=3, lwrSmooth2=3, bbi1=3, bbi2=6, bbi3=12,
                bbi4=24, mtmFast=5, mtmFastSmooth=3, mtmSlow=13, mtmSlowSmooth=8)
ROWS = ('MACD', 'KDJ', 'RSI', 'LWR', 'BBI', 'MTM')


def ratio(a, b, scale=100):
    return sixpulse_ratio(a, b, scale)


def calculate_sixpulse(bars, p):
    if isinstance(bars, list) and isinstance(p, dict):
        lines = sixpulse_lines(bars, p, sys.version_info >= (3, 12))
        if lines is not None:
            return lines
    return sixpulse_scalar(bars, p)
