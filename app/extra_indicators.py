"""Additional OHLCV indicators. Full-window warmup; no lookahead or market calls."""
from nasmarket_scan_native import (
    extra_average as average, extra_extreme as extreme, extra_lines, extra_period as period,
    extra_rolling_sum as rolling_sum,
)
import os
import sys

_native_extra = None
if os.getenv('NAS_MARKET_RUST_SMA', '1') == '1' and sys.version_info[:2] in ((3, 11), (3, 12)):
    from nasmarket_scan_native import extra_indicator as _native_extra

DEFAULTS = {'WMA': 20, 'VWMA': 20, 'DC': 20, 'STOCH': 14, 'CCI': 20,
            'WR': 14, 'ROC': 9, 'MOM': 10, 'OBV': 14, 'CMF': 20, 'VORTEX': 14}


def calculate_extra(bars, name, params):
    if name not in DEFAULTS:
        return None
    return extra_lines(bars, name, params, DEFAULTS[name], _native_extra, sys.version_info[:2] == (3, 12))
