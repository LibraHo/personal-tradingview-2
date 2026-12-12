"""Official OpenD money flow and partial, trade-weighted VWAP."""
import threading
import time

from nasmarket_scan_native import (
    capital_ingest, capital_market_zone as market_zone, capital_flow_points, capital_quote, capital_symbol, capital_vwap,
    finite_number as finite, vwap_daily_points, vwap_thresholds as thresholds_for,
)


def normalize_flow(rows, symbol):
    return capital_flow_points(rows, market_zone(symbol))


class ClassifiedVwapStore:
    """Provide the SQLite transaction and the process-local lock for each incoming snapshot."""
    def __init__(self, connect_db):
        self.connect_db = connect_db
        self.lock = threading.Lock()

    def ingest(self, symbol, ticks, thresholds=None, direction='all', session_close=None):
        return capital_ingest(self, symbol, ticks, thresholds, direction, session_close)

    @staticmethod
    def daily_points(db, symbol, limits, direction):
        return vwap_daily_points(db, symbol, limits, direction, market_zone(symbol))


class CapitalFlowService:
    def __init__(self, bridge, connect_db):
        self.bridge = bridge
        self.store = ClassifiedVwapStore(connect_db)
        self.lock = threading.Lock()
        self.cache = {}
        self.calendar_cache = {}

    validate_symbol = staticmethod(capital_symbol)

    def flow(self, symbol, cycle='intraday'):
        return capital_quote(self, symbol, cycle)

    def vwap(self, symbol, small=None, medium=None, large=None, direction='all'):
        return capital_vwap(self, symbol, (small, medium, large), direction)
