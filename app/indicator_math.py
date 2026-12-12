"""Native moving averages for ordinary quote series, with V1 numeric compatibility."""
import os
from nasmarket_scan_native import indicator_defaults

ADVANCED_DEFAULTS, EXTRA_DEFAULTS = indicator_defaults()

native_msigm8 = native_advanced = _native_smooth = native_macd = native_rsi = native_directional = native_nine_turn = native_aroon = None
if os.getenv('NAS_MARKET_RUST_SMA', '1') == '1':
    try:
        from nasmarket_scan_native import smooth as _native_smooth, macd as native_macd, rsi as native_rsi
        from nasmarket_scan_native import msigm8 as native_msigm8
        from nasmarket_scan_native import advanced_indicator as native_advanced, directional as native_directional
        from nasmarket_scan_native import nine_turn as native_nine_turn, aroon as native_aroon
    except ImportError:
        pass


def smooth(values, period, operation):
    # Larger integers, custom number types and iterators use their Python arithmetic.
    if (_native_smooth is not None and type(values) is list and type(period) is int
            and 0 < period < 2**53):
        return _native_smooth(values, period, operation)
    return None
