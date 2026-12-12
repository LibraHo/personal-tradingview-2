"""Canonical market-data contract. Adapters translate vendor symbols, times and units."""
import time
from datetime import date
from typing import Protocol
from nasmarket_scan_native import (MarketFeed, MarketRouter, market_of, load_provider,
                                   ProviderStreams, RoutedStreams)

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
    """Native feed with an overridable Python provider interface."""


CAPABILITIES = ('history', 'live', 'snapshots', 'search_symbols', 'names', 'depth', 'ticks',
                'option_profile', 'catalog', 'members', 'heatmap', 'emotion', 'trading_days',
                'limit_pool', 'watchlists', 'chip_summary')


class DisabledFeed:
    source_id = 'disabled'
    adjustments = tuple(ADJUSTMENTS)
    live_adjustments = ()


class MarketRoutes(MarketRouter):
    """Resolve each read before crossing a vendor boundary, including mixed-market batches."""
