"""Session boundaries from the selected market's calendar."""
import time
from nasmarket_scan_native import (
    market_annotate, market_close_time, market_expected_day, market_latest_intraday,
    session_fields as native_session_fields,
)


class TradingCalendar:
    def __init__(self, radar):
        self.radar = radar

    def days(self, symbol):
        return self.radar.trading_days(symbol)


def close_time(stamp, symbol, period, days, label='start'):
    return market_close_time(stamp, symbol, period, days, label)


def annotate(bars, symbol, period, days, now=None):
    return market_annotate(bars, symbol, period, days, time.time() if now is None else now)


def expected_day(symbol, days, now=None):
    return market_expected_day(symbol, days, time.time() if now is None else now)


def latest_intraday_close(symbol, period, days, now=None):
    return market_latest_intraday(symbol, period, days, time.time() if now is None else now)
