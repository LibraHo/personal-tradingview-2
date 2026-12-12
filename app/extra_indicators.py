"""Additional OHLCV indicators. Full-window warmup; no lookahead or market calls."""
from nasmarket_scan_native import (
    extra_average as average, extra_extreme as extreme, calculate_extra as _calculate, extra_period as period,
    extra_rolling_sum as rolling_sum,
)
from .indicator_math import EXTRA_DEFAULTS as DEFAULTS
import os
import sys

_native_extra = None
if os.getenv('NAS_MARKET_RUST_SMA', '1') == '1' and sys.version_info[:2] in ((3, 11), (3, 12)):
    from nasmarket_scan_native import extra_indicator as _native_extra


def calculate_extra(bars, name, params):
    return _calculate(bars, name, params, DEFAULTS, _native_extra, sys.version_info[:2] == (3, 12))
