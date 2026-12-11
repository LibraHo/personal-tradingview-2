"""Canonical market-data contract. Adapters translate vendor symbols, times and units."""
import json
import re
import threading
import time
from contextlib import contextmanager
from contextvars import ContextVar
from datetime import date
from importlib import import_module
from typing import Protocol
from nasmarket_scan_native import (market_of, market_route_table, market_batches, market_batch_quotes,
                                   market_identities, market_providers, market_metadata, subscribe_provider, release_provider,
                                   routed_active, routed_connected, routed_subscribe, quote_bars, fetch_quote_history)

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


class MarketData:
    def __init__(self, provider: MarketDataProvider, adjustment, save, *, history=True):
        if not re.fullmatch(r'[a-z0-9_-]{1,64}', provider.source_id):
            raise ValueError('行情源需要稳定的 source_id')
        if adjustment not in ADJUSTMENTS or history and adjustment not in getattr(provider, 'adjustments', ()):
            raise ValueError(f'{provider.source_id} 不支持复权口径 {adjustment}')
        self.provider = provider
        self._adjustment = ContextVar('price_adjustment', default=adjustment)
        self.save = save

    @property
    def adjustment(self):
        return self._adjustment.get()

    @contextmanager
    def using_adjustment(self, basis):
        if basis not in self.provider.adjustments:
            raise ValueError(f'{self.provider.source_id} 不支持{ADJUSTMENTS[basis]}')
        token = self._adjustment.set(basis)
        try:
            yield
        finally:
            self._adjustment.reset(token)

    def time_label(self, symbol, period):
        if not period.endswith('m') or (period == '240m' and not symbol.startswith('US.')):
            return 'date'
        per_series = getattr(self.provider, 'time_label', None)
        if per_series:
            return per_series(symbol, period)
        return getattr(self.provider, 'bar_label', 'start')

    def feature(self, name):
        method = getattr(self.provider, name, None)
        if not callable(method):
            raise ValueError(f'行情源 {self.provider.source_id} 未提供{FEATURE_LABELS.get(name, name)}')
        return method

    @property
    def live(self):
        return self.adjustment in getattr(self.provider, 'live_adjustments', ())

    def for_market(self, symbol_or_market, capability='history'):
        return self

    def metadata(self, symbol=None, period=None):
        return {'provider': self.provider.source_id, 'live_provider': self.provider.source_id, 'adjustment': self.adjustment,
                'adjustment_label': ADJUSTMENTS[self.adjustment], 'live_supported': self.live,
                'historical_chips': getattr(self.provider, 'historical_chips', False) is True}

    def history(self, key, days, end_date=None):
        return fetch_quote_history(self, key, days, end_date, time.time())

    def opening_five(self, symbol, day):
        key = (symbol, '5m', 'regular')
        rows = self.feature('fetch_bars')(key, 0, date.fromisoformat(day), self.adjustment)
        return quote_bars(rows, key, None, self)

    def snapshots(self, symbols):
        rows, stale = self.feature('snapshots')(symbols)
        requested = set(symbols)
        return _native_snapshots(rows, requested, self.provider.source_id), stale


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


class MarketRoutes:
    """Resolve each read before crossing a vendor boundary, including mixed-market batches."""
    def __init__(self, default, basis, config, builtins, save):
        self.routes = market_route_table(default, basis, config, builtins, save, CAPABILITIES, MarketData, load_provider)

    def for_market(self, symbol_or_market, capability='history'):
        return self.routes[market_of(symbol_or_market)][capability]

    def configured_providers(self):
        return market_providers(self.routes)

    def route_identities(self):
        return market_identities(self.routes)

    @property
    def identity(self):
        identities = self.route_identities()
        for market in identities:
            identities[market]['adjustment'] = self.for_market(market).adjustment
        return json.dumps(identities, sort_keys=True, separators=(',',':'))

    def metadata(self, symbol, period=None):
        market = market_of(symbol)
        history = self.for_market(market)
        live = self.for_market(market, 'live')
        return market_metadata(history, live, symbol, period, ADJUSTMENTS)

    def history(self, key, days, end_date=None):
        return self.for_market(key[0]).history(key, days, end_date)

    def opening_five(self, symbol, day):
        return self.for_market(symbol).opening_five(symbol, day)

    def batches(self, symbols, capability):
        return market_batches(self.for_market, symbols, capability)

    def snapshots(self, symbols):
        return market_batch_quotes(self.batches(symbols, 'snapshots'), symbols)


class ProviderStreams:
    """One vendor subscription per logical series, shared by all chart listeners."""
    def __init__(self, market, publish, listeners, limit):
        self.market, self.publish = market, publish
        self.listeners, self.limit = listeners, limit
        self.active = {}
        self.lock = threading.RLock()

    def _emitter(self, key, basis):
        def emit(rows):
            bars = quote_bars(rows, key, basis, None)
            return self.publish(key, bars)
        return emit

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
