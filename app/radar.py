"""Read-only market radar using the existing OpenD connection and SQLite cache."""
import asyncio
import re
from datetime import date
import time

from nasmarket_scan_native import (
    radar_select_feed as select_feed, radar_market,
    GridRequest, radar_breadth as distribution_summary, radar_call, radar_request, radar_routed,
    radar_save_labels as save_labels, radar_sectors as US_SECTORS, radar_snapshot, radar_trading_days,
)

BOARD = re.compile(r'^(?:SH|SZ|US)\.(?:BK|LIST)[0-9]{1,10}$')
SYMBOL = re.compile(r'^(?:US\.[A-Z0-9.]{1,12}|(?:SH|SZ)\.(?:[0-9]{6}|(?:BK|LIST)[0-9]{1,10}))$')


class Radar:
    def __init__(self, bridge, connect_db):
        self.bridge = bridge
        self.connect_db = connect_db
        self.last_call = 0.0

    def cached(self, key, ttl, fetch, *, lock=None):
        with (self.bridge.lock if lock is None else lock):
            return radar_snapshot(self.connect_db, key, ttl, fetch, time.time)

    def call(self, method, **kwargs):
        from moomoo import RET_OK
        return radar_call(self, method, kwargs, time, RET_OK)

    @staticmethod
    def market(market):
        from moomoo import Market
        return radar_market(market, Market)

    def catalog(self, market, kind):
        return radar_request(self, 'catalog', market, kind)

    def members(self, symbol):
        return radar_request(self, 'members', symbol)

    def heatmap(self, market, kind, page):
        if kind == 'liquidity':
            return self.liquidity(market, page)
        return radar_request(self, 'heatmap', market, kind, page)

    def emotion(self, market, symbol=''):
        return radar_request(self, 'emotion', market, symbol)

    def trading_days(self, symbol, start=None, end=None):
        return radar_trading_days(self, symbol, start, end)

    trading_days_between = trading_days


def bind_opend_radar(bridge, connect_db):
    radar = Radar(bridge, connect_db)
    for feature in ('catalog', 'members', 'heatmap', 'emotion', 'trading_days', 'trading_days_between'):
        setattr(bridge, feature, getattr(radar, feature))
    return radar


class ProviderRadar:
    def __init__(self, cache, market_data):
        self.cache, self.market_data = cache, market_data

    def cached(self, key, *args, **kwargs):
        # Auxiliary analytics already include the actual contributing provider in their keys.
        return self.cache.cached(key, *args, **kwargs)

    def request(self, capability, scope, *args):
        return radar_routed(self, capability, scope, args, select_feed)

    def catalog(self, market, kind):
        return self.request('catalog', market, kind)

    def members(self, symbol):
        return self.request('members', symbol)

    def heatmap(self, market, kind, page):
        if kind == 'liquidity':
            return self.liquidity(market, page)
        return self.request('heatmap', market, kind, page)

    def emotion(self, market, symbol=''):
        return self.request('emotion', market, symbol)

    def trading_days(self, symbol):
        return select_feed(self.market_data, symbol, 'trading_days').feature('trading_days')(symbol)


def install(app, bridge, connect_db, external=None, opend_radar=None):
    from fastapi import HTTPException
    radar = opend_radar or bind_opend_radar(bridge, connect_db)
    if external is not None:
        radar = ProviderRadar(radar, external)

    async def invoke(callback, *args):
        try:
            return await asyncio.to_thread(callback, *args)
        except (ValueError, ImportError, AttributeError) as exc:
            raise HTTPException(422, str(exc)) from exc
        except Exception as exc:
            raise HTTPException(503, f'板块数据暂不可用：{exc}') from exc

    app.state.radar_query = invoke

    @app.get('/api/chart/time-grid')
    async def time_grid(symbol: str, period: str, mode: str, day: date, label: str = 'start'):
        grid = GridRequest(symbol, period, mode, day, label, radar, external, select_feed)
        try:
            days = await grid.request(invoke, False)
        except HTTPException:
            retry = grid.request(invoke, True)
            if retry is None:
                raise
            days = await retry
        return grid.result(days, external, select_feed, time.time())

    app.state.time_grid = time_grid

    from .industry_liquidity import liquidity_report

    def liquidity_data(market, page=''):
        if page in ('flows', 'flows-status', 'world'):
            from .industry_liquidity import flow_report
            if market != 'CN' or external is None:
                raise ValueError('该市场未提供行业净流入')
            feed = select_feed(external, 'CN', 'limit_pool')
            provider = getattr(getattr(feed, 'provider', None), 'source_id', '')
            if provider != 'eastmoney' and (feed is not external or provider == 'disabled'):
                raise ValueError('当前行情源未启用东方财富行业资金')
            if page == 'world':
                from .industry_liquidity import world_report
                return world_report(radar)
            return flow_report(connect_db, page == 'flows')
        return liquidity_report(radar, connect_db, market, page)

    radar.liquidity = liquidity_data

    @app.get('/api/radar/liquidity')
    async def liquidity(market: str = 'CN'):
        return await invoke(radar.liquidity, market)

    @app.get('/api/radar/catalog')
    async def catalog(market: str = 'CN', kind: str = 'industry'):
        return await invoke(radar.catalog, market, kind)

    @app.get('/api/radar/members')
    async def members(symbol: str):
        return await invoke(radar.members, symbol)

    @app.get('/api/radar/heatmap')
    async def heatmap(market: str = 'CN', kind: str = 'industry', page: str = ''):
        return await invoke(radar.heatmap, market, kind, page)

    @app.get('/api/radar/emotion')
    async def emotion(market: str = 'CN', symbol: str = ''):
        return await invoke(radar.emotion, market, symbol)
    return radar
