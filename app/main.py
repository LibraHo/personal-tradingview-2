from __future__ import annotations

import asyncio
from inspect import signature
import json
import math
import os
import re
import sqlite3
import sys
import time
from contextlib import AsyncExitStack, ExitStack, asynccontextmanager, contextmanager
from contextvars import ContextVar
from functools import lru_cache, wraps
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo
from typing import Literal

from fastapi import FastAPI, HTTPException, Request, WebSocket, WebSocketDisconnect
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field

from .market_data import (CAPABILITIES, MarketRoutes, DisabledFeed, RoutedStreams, QuotePermissionError, market_of)
from .broker_provider import broker_config
from .indicators import calculate, check_inputs
from nasmarket_scan_native import indicator_worker, market_access, public_entry_html, chart_key, market_session_fields, ChartStream, StreamMaintenance, stream_update, stream_notify
from .python_indicator_worker import validate_code, validate_inputs
from .opend_market import PERIODS, OpenDMarket, frame_to_bars, opend_kline, period_from_push, push_matches, subscription_key
from . import drawing_api, native_cache, scan_calendar
from .opend_connection import scan_history_call
from .entry_urls import https_origin, trading_url
from .stock_search import maintain_directory
from .opening_range import range_times, select_opening_range
from nasmarket_scan_native import (
    history_scope, history_prices, scoped_history, market_start,
    quote_status, quote_retry, quote_feature, quote_search, quote_chip_summary, names_request, snapshot_request,
    history_refresh, history_tail,
    OpeningSession, chart_evaluation, chart_indicator_bars, chart_indicator_result, chart_formula,
    formula_validation, chart_formula_request,
)
from .capital_flow import CapitalFlowService
from .scan_io import drive, limited_thread, scoped_thread

ET = ZoneInfo('America/New_York')
CN_TZ = ZoneInfo('Asia/Shanghai')
DB = os.getenv('DB_PATH', '/data/market.sqlite3')

from nasmarket_scan_native import watchlist_sync, watchlist_merge
from nasmarket_scan_native import get_public_setting, put_public_setting, setting as _native_setting

MAX_STREAMS = int(os.getenv('MAX_ACTIVE_STREAMS', '32'))
REFRESH = int(os.getenv('HISTORY_REFRESH_SECONDS', '120'))
DEFAULT_DAYS = int(os.getenv('HISTORY_DAYS', '5'))
HISTORY_LOOKBACK_DAYS = max(30, int(os.getenv('HISTORY_LOOKBACK_DAYS', '3650')))
BROWSED_CACHE_DAYS = max(1, int(os.getenv('BROWSED_CACHE_DAYS', '7')))
RETENTION_DAYS = max(1, int(os.getenv('CACHE_RETENTION_DAYS', '30')))
DAILY_HISTORY_DAYS = max(1, int(os.getenv('DAILY_HISTORY_DAYS', '730')))
DAILY_RETENTION_DAYS = max(DAILY_HISTORY_DAYS, int(os.getenv('DAILY_CACHE_RETENTION_DAYS', '1825')))
SYMBOL_RE = re.compile(r'^(?:US\.[A-Z0-9.]{1,12}|(?:SH|SZ)\.(?:[0-9]{6}|(?:BK|LIST)[0-9]{1,10}))$')
ARCHIVE_SYMBOL_RE = re.compile(r'(?:US\.[A-Z][A-Z0-9.\-]{0,15}(?:\d{6}[CP]\d{1,10})?|(?:SH|SZ)\.\d{8}|BJ\.\d{6})')
LONG_PERIODS = {'1d','1w','1mo'}
WEEKLY_HISTORY_DAYS = max(1,int(os.getenv('WEEKLY_HISTORY_DAYS','1825')))
MONTHLY_HISTORY_DAYS = max(1,int(os.getenv('MONTHLY_HISTORY_DAYS','3650')))
LONG_RETENTION_DAYS = max(DAILY_RETENTION_DAYS,WEEKLY_HISTORY_DAYS,MONTHLY_HISTORY_DAYS,int(os.getenv('LONG_CACHE_RETENTION_DAYS','3650')))

# Cover the 20 prior sessions even around extended exchange holidays.
CN_VOLUME_HISTORY_DAYS = 60

def default_history_days(period, symbol=''):
    return native_cache.history_days(sys.modules[__name__], period, symbol, False)


def retention_days(period, symbol=''):
    return native_cache.history_days(sys.modules[__name__], period, symbol, True)


MODES = {'all', 'extended', 'regular'}
listeners: dict[tuple[str, str, str], set[asyncio.Queue]] = {}
last_fetch: dict[tuple[str, str, str, str], float] = {}
fetch_locks: dict[tuple[str, str, str], asyncio.Lock] = {}
history_failures: dict[tuple[str, str, str, str], tuple[float, str, str]] = {}
python_slots = asyncio.Semaphore(1)
strategy_leases = {}
loop = None


@contextmanager
def connect_db():
    db = sqlite3.connect(DB, timeout=10)
    db.row_factory = sqlite3.Row
    db.execute('PRAGMA journal_mode=WAL')
    db.execute('PRAGMA busy_timeout=5000')
    try:
        yield db
        db.commit()
    except Exception:
        db.rollback()
        raise
    finally:
        db.close()


def init_db():
    Path(DB).parent.mkdir(parents=True, exist_ok=True)
    native_cache.initialize_history(DB, native_cache.database_error)


def prune_cache():
    return native_cache.prune_market_history(sys.modules[__name__])


def validate(symbol, period, mode, *, fill_history=False):
    return chart_key(sys.modules[__name__], symbol, period, mode, fill_history)


def session_fields(ts, symbol='US.AAPL'):
    return _session_fields(ts, symbol.startswith('US.'))


_session_fields = lru_cache(maxsize=4096)(market_session_fields)


def row_to_bar(row, include_observation=False):
    return native_cache.history_row(sys.modules[__name__], row, include_observation)


_default_row_to_bar = row_to_bar


def _read_cached_bars(key, since, limit=None, *, before=None, through=None, include_observation=False):
    return native_cache.cached_bars(sys.modules[__name__], key, since, limit, before, through,
                                    include_observation, scan_service.job_connection.get())


def save_bars(key, bars):
    return native_cache.persist_bars(sys.modules[__name__], key, bars)


def read_bars(key, days, limit, *, include_observation=False):
    return native_cache.recent_history(sys.modules[__name__], key, days, limit, include_observation)


def read_scan_bars(key, days, limit):
    return read_bars(key,days,limit,include_observation=True)


def sync_state(key):
    found, days, success, latest = native_cache.sync_state(DB, cache_key(key), native_cache.database_error)
    return (int(days), float(success), latest) if found else (0, 0, latest)


def refresh_span(key, days, known_days=0, latest=None, last_success=0):
    return native_cache.history_refresh_span(sys.modules[__name__], key, days, known_days, latest, last_success)


def save_sync_state(key, days):
    native_cache.save_sync_state(DB, cache_key(key), days, time.time(), native_cache.database_error)


def read_bars_before(key, before, limit):
    cutoff = int(time.time()) - HISTORY_LOOKBACK_DAYS*86400
    return _read_cached_bars(key, cutoff, limit, before=before)


def run_python_indicator(code, bars, inputs=None):
    worker = Path(__file__).with_name('python_indicator_worker.py')
    return chart_formula(sys.modules[__name__], code, bars, inputs, worker)


def stream_error(key, message):
    if loop:
        loop.call_soon_threadsafe(notify_stream, key, {'type':'error','message':message})


def Bridge():
    if 'NAS_MARKET_QUOTE_TRIAL' in os.environ:
        from .trial_quotes import TrialQuotes
        return TrialQuotes(connect_db, listeners, stream_error)
    return OpenDMarket(connect_db, listeners, stream_error)


def on_provider_bars(key, bars):
    if loop is not None:
        asyncio.run_coroutine_threadsafe(publish(key, bars), loop)


from .radar import bind_opend_radar
from .market_analytics import EastmoneyLimits
bridge = Bridge()
capital_service = CapitalFlowService(bridge, connect_db)
opend_radar = bind_opend_radar(bridge, connect_db)
market_data = MarketRoutes(os.getenv('MARKET_DATA_PROVIDER','opend'), os.getenv('MARKET_DATA_ADJUSTMENT','qfq').lower(),
                           json.loads(os.getenv('MARKET_DATA_ROUTES','{}')),
                           {'opend':bridge,'disabled':DisabledFeed(),'eastmoney':EastmoneyLimits()}, save_bars)
streams = RoutedStreams(market_data, on_provider_bars, listeners, MAX_STREAMS)
_scope = ContextVar('market_cache_scope', default=None)


def scope_for(symbol, period=None):
    return history_scope(sys.modules[__name__], symbol, period)


def chart_prices(symbol, adjustment):
    return history_prices(market_data, symbol, adjustment)


def scoped(function):
    parameters = signature(function)
    @wraps(function)
    async def call(*args, **kwargs):
        bound = parameters.bind(*args, **kwargs)
        bound.apply_defaults()
        with ExitStack() as stack:
            return await drive(scoped_history(sys.modules[__name__], stack, bound.arguments, function, args, kwargs))
    return call


@scoped
async def publish(key, bars):
    await drive(stream_update(sys.modules[__name__], key, bars))


def notify_stream(key, item):
    stream_notify(listeners, key, item)


def stream_connected(key):
    return streams.connected(key)


async def maintenance():
    driver = StreamMaintenance(sys.modules[__name__])
    action = driver.advance()
    while True:
        try:
            await action
        except Exception as error:
            action = driver.advance(error)
        else:
            action = driver.advance()


@asynccontextmanager
async def lifespan(app):
    async with AsyncExitStack() as cleanup:
        try:
            await drive(market_start(sys.modules[__name__], cleanup))
            if 'NAS_MARKET_SNAPSHOT_DATE' not in os.environ:
                from .industry_liquidity import daily_collection
                await cleanup.enter_async_context(daily_collection(scan_service))
                from .scan_prewarm import scheduled_history
                await cleanup.enter_async_context(scheduled_history(sys.modules[__name__]))
            yield
        finally:
            from . import market_analysis
            market_analysis.local_bar_reader = None


app = FastAPI(title='NAS Market', lifespan=lifespan)


@app.middleware('http')
async def auth(request: Request, call_next):
    header = os.getenv('TRUSTED_USER_HEADER', '')
    code, detail, drawing = market_access(
        request.method, request.url.path, request.headers.get('origin', ''), str(request.base_url).rstrip('/'),
        request.headers.get('sec-fetch-site', ''), not header or bool(request.headers.get(header)),
    )
    if code != 200:
        return JSONResponse({'detail': detail}, status_code=code)
    if drawing:
        try:
            drawing_api.authenticate(request)
        except HTTPException as exc:
            return JSONResponse({'detail': exc.detail}, status_code=exc.status_code)
        try:
            length = int(request.headers.get('content-length', '0'))
        except ValueError:
            return JSONResponse({'detail': '请求长度无效'}, status_code=400)
        if length > 32768:
            return JSONResponse({'detail': '请求过大'}, status_code=413)
    return await call_next(request)


@app.get('/api/status')
def status(market: str = 'US'):
    return quote_status(sys.modules[__name__], market)


@app.post('/api/quote/retry')
def retry_quote(symbol: str):
    return quote_retry(sys.modules[__name__], symbol)


@app.get('/api/cache/status')
def cache_status(symbol: str | None = None):
    return native_cache.market_cache_info(sys.modules[__name__], symbol)


@app.get('/api/trading-config')
def trading_config(request: Request):
    return {'url': trading_url(request.url.hostname)}


@app.get('/api/depth')
def depth(symbol: str):
    return quote_feature(sys.modules[__name__], 'depth', symbol, ())


@app.get('/api/order-flow')
def order_flow(symbol: str):
    return quote_feature(sys.modules[__name__], 'ticks', symbol, ())


@app.get('/api/capital-flow')
def capital_flow(symbol: str, cycle: str = 'intraday'):
    return quote_feature(sys.modules[__name__], 'flow', symbol, (cycle,))


@app.get('/api/classified-vwap')
def classified_vwap(symbol: str, small: float | None = None, medium: float | None = None,
                    large: float | None = None, direction: str = 'all'):
    return quote_feature(sys.modules[__name__], 'vwap', symbol, (small, medium, large, direction))


@app.get('/api/option-profile')
def option_volume_profile(symbol: str, expiry: str = '', chain: bool = False):
    return quote_feature(sys.modules[__name__], 'option_profile', symbol, (expiry, True) if chain else (expiry,))


@app.get('/api/symbols/search')
def search_symbols(q: str = '', market: str = 'CN', limit: int = 12):
    return quote_search(sys.modules[__name__], q, market, limit)


@app.get('/api/symbols/names')
async def symbol_names(symbols: str, prefer_cache: bool = False):
    return await drive(names_request(sys.modules[__name__], symbols, prefer_cache))


@app.get('/api/chips/summary')
def chip_summary(market: str, offset: int = 0, limit: int = 20):
    return quote_chip_summary(sys.modules[__name__], market, offset, limit)


@app.get('/api/quotes')
async def quotes(symbols: str):
    return await drive(snapshot_request(sys.modules[__name__], symbols))


def cache_key(key):
    return (scope_for(*key[:2]), *key)


def history_needs_refresh(key, days, known, success):
    return native_cache.history_needs_refresh(sys.modules[__name__], key, days, known, success)


@scoped
async def refresh_history(key, days, force=False):
    started = time.monotonic()
    app = sys.modules[__name__]
    async with fetch_locks.setdefault(key, asyncio.Lock()):
        return await drive(history_refresh(app, key, days, started, force))


@scoped
async def scan_tail(symbol,period,mode,days):
    """Refresh only the scanner's missing tail and return the rows actually observed."""
    key = validate(symbol, period, mode)
    started = time.monotonic()
    async def fetch():
        async with fetch_locks.setdefault(key, asyncio.Lock()):
            return await drive(history_tail(sys.modules[__name__], key, days, started))
    return await scan_history_call(fetch)


async def actual_price_bars(*args, **kwargs):
    # Plan levels and execution deviation limits are denominated in actual prices.
    with market_data.for_market(args[0] if args else kwargs['symbol']).using_adjustment('none'):
        return await bars(*args, **kwargs)


@app.get('/api/bars')
async def bars_response(symbol: str, period: str = '5m', mode: str = 'all', days: int | None = None,
                        limit: int = 5000, refresh: bool = False, prefer_cache: bool = False,
                        adjustment: Literal['none'] | None = None):
    result = await bars(symbol, period, mode, days, limit, refresh, prefer_cache, adjustment)
    return await asyncio.to_thread(JSONResponse, result)


@scoped
async def bars(symbol: str, period: str = '5m', mode: str = 'all', days: int | None = None, limit: int = 5000,
               refresh: bool = False, prefer_cache: bool = False, adjustment: Literal['none'] | None = None):
    request = native_cache.BarsRequest(sys.modules[__name__], symbol, period, mode, days, limit, refresh, prefer_cache)
    done, value = request.step(None)
    while not done:
        done, value = request.step(await value)
    return value


def remember_history_window(key, start, end):
    native_cache.remember_window(DB, cache_key(key), start, end, time.time(), native_cache.database_error)


@app.get('/api/bars/window')
@scoped
async def bars_window(symbol: str, period: str, mode: str, start: int, end: int, adjustment: Literal['none'] | None = None):
    page = native_cache.HistoryPage.window(sys.modules[__name__], symbol, period, mode, start, end)
    return await _history_page(page)


async def _history_page(page):
    terminal = page.terminal()
    if terminal is not None:
        return terminal
    async with page.lock():
        return await drive(page.load())


@app.get('/api/bars/older')
@scoped
async def older_bars(symbol: str, period: str, mode: str, before: int, limit: int = 1000, adjustment: Literal['none'] | None = None):
    return await older_history_page(symbol,period,mode,before,limit)


@scoped
async def older_history_page(symbol,period,mode,before,limit, *, scan=False, expansion=1):
    async def fetch():
        page = native_cache.HistoryPage.older(sys.modules[__name__], symbol, period, mode, before, limit, scan, expansion)
        return await _history_page(page)
    return await scan_history_call(fetch) if scan else await fetch()


@app.get('/api/indicators')
async def indicators(symbol: str, period: str, mode: str, name: str, params: str = '{}', reset: str = 'session', days: int | None = None):
    service = sys.modules[__name__]
    response = await chart_indicator_bars(service, symbol, period, mode, days, name)
    return chart_indicator_result(service, response, name, params, reset)


@app.get('/api/opening-range')
@scoped
async def opening_range(symbol: str, date: str | None = None):
    session = OpeningSession(sys.modules[__name__], symbol, date)
    if (pending := session.forming()) is not None:
        return pending
    async with session.lock():
        return await drive(session.read())


class PythonIndicatorRequest(BaseModel):
    adjustment: Literal['none'] | None = None
    symbol: str = ''
    period: str = '5m'
    mode: str = 'all'
    code: str
    inputs: dict = Field(default_factory=dict)


@app.post('/api/python-indicator/validate')
def validate_python_indicator(request: PythonIndicatorRequest):
    return formula_validation(sys.modules[__name__], request, False)


@app.post('/api/python-indicator')
async def python_indicator(request: PythonIndicatorRequest):
    return await drive(chart_formula_request(sys.modules[__name__], request))


class Setting(BaseModel):
    value: object
    drawing_revision: int | None = None
    initialize: bool = False


class StrategyEvaluation(BaseModel):
    config: dict
    lease: bool = False


@app.post('/api/strategy/evaluate')
async def strategy_evaluate(request: StrategyEvaluation):
    from . import strategy_rules
    return await drive(chart_evaluation(sys.modules[__name__], request, strategy_rules))


def merge_watchlists(workspace, remote_groups, provider='opend', selected_markets=('US','CN')):
    return watchlist_merge(workspace, remote_groups, provider, selected_markets, SYMBOL_RE)


merge_moomoo_groups = merge_watchlists


@app.post('/api/watchlists/import-moomoo', include_in_schema=False)
@app.post('/api/watchlists/import')
async def import_watchlists(market: str | None = None):
    return await asyncio.to_thread(watchlist_sync, sys.modules[__name__], market)


def public_setting(key, payload=None, initialize=False):
    return _native_setting(DB, key, payload, initialize)


@app.get('/api/settings/{key}')
def get_setting(key: str, drawings_only: bool = False, since: int = -1):
    return get_public_setting(DB, key, drawings_only, since, drawing_store)


@app.put('/api/settings/{key}')
def put_setting(key: str, setting: Setting):
    return put_public_setting(DB, key, setting, drawing_store)


@app.websocket('/api/stream')
async def stream(ws: WebSocket):
    await run_chart_stream(ws, os.getenv('TRUSTED_USER_HEADER', ''))


async def run_chart_stream(ws, trusted_header):
    session = ChartStream(sys.modules[__name__], ws, trusted_header)
    try:
        action = session.advance(None)
        while action is not None:
            try:
                result = await action
            except BaseException as error:
                action = session.reject(error)
            else:
                action = session.advance(result)
    finally:
        session.release()


drawing_store = drawing_api.install(app, connect_db, database_path=lambda: DB)

from .market_analysis import install as install_market_analysis
install_market_analysis(app, connect_db, path='/api/market-analysis', synchronous=False,
                        archive_path=lambda: DB, market_db=True)

from .review import install as install_review
install_review(app, connect_db, database_path=lambda: DB)

from .radar import install as install_radar
radar_service = install_radar(app, bridge, connect_db, external=market_data, opend_radar=opend_radar)
from .scan_service import ScanService
from .scan_api import install as install_scan
scan_service = ScanService(sys.modules[__name__], radar_service, database_path=lambda: DB)
install_scan(app, scan_service)

from .news_api import install as install_news
install_news(app, scan_service.db)

STATIC = Path(__file__).parent / 'static'
if STATIC.exists():
    app.mount('/assets', StaticFiles(directory=STATIC / 'assets'), name='assets')

@app.get('/{path:path}')
def frontend(path: str):
    if not STATIC.exists():
        raise HTTPException(404, '前端尚未构建')
    html = (STATIC / 'index.html').read_text(encoding='utf-8')
    entry = public_entry_html(html, https_origin('TRADING_URL'), https_origin('PUBLIC_TRADING_URL'))
    return HTMLResponse(entry, headers={'Cache-Control':'no-store, max-age=0'})
