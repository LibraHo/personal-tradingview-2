"""Intersect recurring monitor windows with the exchange calendar. Timestamps are UTC seconds."""
from dataclasses import dataclass
import os
from nasmarket_scan_native import (
    validate_windows, monitor_minute as minute, monitor_segments as market_segments,
    monitor_os_windows, monitor_os_fixed, monitor_symbol_market as market_of, monitor_scope_markets,
)
from zoneinfo import ZoneInfo

_native_windows = _native_slot = _native_fixed = None
if os.getenv('NAS_MARKET_RUST_SESSIONS', '1') != '0':
    try:
        from nasmarket_scan_native import (monitor_windows as _native_windows, monitor_slot as _native_slot,
                                           monitor_fixed as _native_fixed)
    except ImportError:
        pass

ZONES = {'CN': ZoneInfo('Asia/Shanghai'), 'US': ZoneInfo('America/New_York')}
DEFAULTS = {'CN': [(570,690),(780,900)], 'US': [(570,960)]}


@dataclass(frozen=True)
class SessionWindow:
    start: float
    end: float
    mode: str
    trade_day: str
    # Last instant allowed for market-data requests (a fixed close runs within its minute).
    deadline: float
    regular_close: float | None = None

    def close_for(self, period):
        # Mainland review rechecks the last regular bar. US minutes continue trading after close.
        return self.regular_close if self.mode=='regular' or not period.endswith('m') else None


def scope_markets(scope):
    return monitor_scope_markets(scope, ZONES)


def _spans(monitor, market, now, kind, previous_close, close_slot, select):
    if _native_windows is not None and type(monitor) is dict and (kind is None or type(kind) is str):
        result = _native_windows(monitor, market, now, kind, previous_close, close_slot, select)
        if result is not None:
            return result
    return monitor_os_windows(monitor, market, now, kind, previous_close, close_slot, select, ZONES)


def windows_for(monitor, market, now, kind, previous_close=False):
    return [SessionWindow(*row) for row in _spans(monitor, market, now, kind, previous_close, False, False)]


def active_session(monitor, market, now, kind, close_slot=False, previous_close=False):
    rows = _spans(monitor, market, now, kind, previous_close, close_slot, True)
    return SessionWindow(*rows[0]) if rows else None


def fixed_now(monitor, market, now, kind):
    if _native_fixed is not None and type(monitor) is dict and (kind is None or type(kind) is str):
        match = _native_fixed(monitor, market, now, kind)
        if match is not None:
            return match
    return monitor_os_fixed(monitor, market, now, kind, ZONES)
