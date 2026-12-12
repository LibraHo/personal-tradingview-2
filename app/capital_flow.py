"""Official OpenD money flow and partial, trade-weighted VWAP."""
import json
import threading
import time
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    VwapBatch, capital_flow_points, capital_quote, capital_symbol, capital_vwap, vwap_checkpoint,
    finite_number as finite, vwap_daily_points, vwap_minutes, vwap_thresholds as thresholds_for,
)


def market_zone(symbol):
    return ZoneInfo('America/New_York' if symbol.startswith('US.') else 'Asia/Shanghai')


def normalize_flow(rows, symbol):
    return capital_flow_points(rows, market_zone(symbol))


class ClassifiedVwapStore:
    """Provide the SQLite transaction and the process-local lock for each incoming snapshot."""
    def __init__(self, connect_db):
        self.connect_db = connect_db
        self.lock = threading.Lock()

    def ingest(self, symbol, ticks, thresholds=None, direction='all', session_close=None):
        limits = thresholds_for(symbol, thresholds)
        if direction not in {'all', 'buy', 'sell'}:
            raise ValueError('成交方向须为 all、buy 或 sell')
        config = json.dumps(dict(v=2, thresholds=limits, close=session_close))
        zone = market_zone(symbol)
        batch = VwapBatch(ticks, zone)
        with self.lock, self.connect_db() as db:
            result = vwap_checkpoint(batch, db, symbol, config, limits, direction, session_close or 960, zone)
        if batch.day is not None:
            result['points'] = vwap_minutes(result['points'], batch.day, direction)
        return result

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
