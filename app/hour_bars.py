"""US session-aligned candles from OpenD hourly history and corrected live bars."""
from nasmarket_scan_native import market_hour_bars, market_hour_bucket


def is_us_hour(symbol, period):
    return symbol.startswith('US.') and period in {'120m', '240m'}


def hour_bucket(stamp, period, label='start'):
    return market_hour_bucket(stamp, period, label)


def aggregate_hours(bars, period, label='start'):
    return market_hour_bars(bars, period, label)
