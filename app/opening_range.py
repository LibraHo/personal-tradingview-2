"""Confirmed regular-session opening-five-minute range, independent of chart period."""
from nasmarket_scan_native import (
    opening_bar as _native_bar, opening_times as _native_times, opening_day_fields, opening_select,
)


def range_times(symbol, day):
    return opening_day_fields(symbol, day, _native_times)


def select_opening_range(rows, symbol, times, label=None):
    return opening_select(rows, symbol, times, label, _native_bar)
