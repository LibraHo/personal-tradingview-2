"""Intersect recurring monitor windows with the exchange calendar. Timestamps are UTC seconds."""
from dataclasses import dataclass
from nasmarket_scan_native import (
    monitor_windows as _native_windows, monitor_slot as _native_slot, monitor_fixed as _native_fixed,
    validate_windows, monitor_minute as minute, monitor_segments as market_segments,
    session_windows, session_fixed, session_close_for, monitor_symbol_market as market_of, monitor_scope_markets,
)
from zoneinfo import ZoneInfo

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
        return session_close_for(self.mode, self.regular_close, period)


def scope_markets(scope):
    return monitor_scope_markets(scope, ZONES)


def windows_for(monitor, market, now, kind, previous_close=False):
    return session_windows(monitor, market, now, kind, previous_close, False, False,
                           ZONES, SessionWindow, _native_windows is not None)


def active_session(monitor, market, now, kind, close_slot=False, previous_close=False):
    return session_windows(monitor, market, now, kind, previous_close, close_slot, True,
                           ZONES, SessionWindow, _native_windows is not None)


def fixed_now(monitor, market, now, kind):
    return session_fixed(monitor, market, now, kind, ZONES, _native_fixed is not None)
