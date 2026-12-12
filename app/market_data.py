"""Canonical market-data contract. Adapters translate vendor symbols, times and units."""
import threading
import time
from contextlib import contextmanager
from contextvars import ContextVar
from datetime import date
from importlib import import_module
from typing import Protocol
from nasmarket_scan_native import (MarketFeed, MarketRouter, market_of, market_route_table,
                                   subscribe_provider, release_provider, routed_active, routed_connected, routed_subscribe)

from nasmarket_scan_native import (normalize_bar as _native_bar, normalize_snapshots as _native_snapshots,
                                   chip_levels as _native_chips, historical_chip_fields, finite_number, optional_number)


ADJUSTMENTS = {'none': '不复权', 'qfq': '前复权', 'hfq': '后复权'}


FEATURE_LABELS = {'snapshots':'报价快照','depth':'盘口深度','ticks':'逐笔成交',
                  'option_profile':'期权成交分布','search_symbols':'证券搜索','catalog':'板块目录',
                  'members':'板块成分','heatmap':'板块热力图','emotion':'涨跌分布','trading_days':'交易日历','watchlists':'自选分组','fetch_bars':'历史 K 线','limit_pool':'涨跌停池','chip_summary':'筹码汇总快照'}


class QuotePermissionError(RuntimeError):
    pass


class MarketDataProvider(Protocol):
    source_id: str
    adjustments: tuple[str, ...]
    live_adjustments: tuple[str, ...]

    def fetch_bars(self, key: tuple[str, str, str], days: int,
                   end_date: date | None, adjustment: str) -> list[dict]:
        """UTC seconds, OHLC, volume in shares and turnover in quote currency."""
        ...

    def snapshots(self, symbols: list[str]) -> tuple[list[dict], bool]:
        """Actual quoted prices, keyed by canonical symbol, and a stale flag."""
        ...


def normalize_bar(row, key=None, adjustment=None):
    return _native_bar(row, key, adjustment)


class MarketData(MarketFeed):
    def __init__(self, provider: MarketDataProvider, adjustment, save, *, history=True):
        self.provider = provider
        self._adjustment = ContextVar('price_adjustment', default=adjustment)
        self.save = save

    @contextmanager
    def using_adjustment(self, basis):
        token = self._select_basis(basis)
        try:
            yield
        finally:
            self._adjustment.reset(token)


def load_provider(setting, opend):
    if setting == 'opend':
        return opend
    module, sep, factory = setting.partition(':')
    if not sep:
        raise ValueError('MARKET_DATA_PROVIDER 须为 opend 或 module:factory')
    return getattr(import_module(module), factory)()

CAPABILITIES = ('history', 'live', 'snapshots', 'search_symbols', 'names', 'depth', 'ticks',
                'option_profile', 'catalog', 'members', 'heatmap', 'emotion', 'trading_days',
                'limit_pool', 'watchlists', 'chip_summary')


class DisabledFeed:
    source_id = 'disabled'
    adjustments = tuple(ADJUSTMENTS)
    live_adjustments = ()


class MarketRoutes(MarketRouter):
    """Resolve each read before crossing a vendor boundary, including mixed-market batches."""
    def __init__(self, default, basis, config, builtins, save):
        self.routes = market_route_table(default, basis, config, builtins, save, CAPABILITIES, MarketData, load_provider)


class ProviderStreams:
    """One vendor subscription per logical series, shared by all chart listeners."""
    def __init__(self, market, publish, listeners, limit):
        self.market, self.publish = market, publish
        self.listeners, self.limit = listeners, limit
        self.active = {}
        self.lock = threading.RLock()

    def subscribe(self, key):
        with self.lock:
            subscribe_provider(self, key, time.monotonic)

    def unsubscribe_unused(self):
        with self.lock:
            release_provider(self, time.monotonic, False)

    def close(self):
        with self.lock:
            release_provider(self, time.monotonic, True)


class RoutedStreams:
    def __init__(self, routes, publish, listeners, limit):
        self.routes, self.limit = routes, limit
        self.lock = threading.RLock()
        self.last_error = None
        self.managers = {market:ProviderStreams(routes.for_market(market,'live'), publish, listeners, limit)
                         for market in ('US','CN')}

    @property
    def active(self):
        with self.lock:
            return routed_active(self.managers)

    def connected(self, key):
        with self.lock:
            return routed_connected(self.managers, key)

    def subscribe(self, key):
        with self.lock:
            routed_subscribe(self, key)

    def unsubscribe_unused(self):
        with self.lock:
            for manager in self.managers.values():
                manager.unsubscribe_unused()

    def close(self):
        with self.lock:
            for manager in self.managers.values():
                manager.close()
