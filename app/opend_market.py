"""OpenD adapter for normalized market data and live subscriptions."""
import os
import sys
import threading
import time
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    OpenDQuoteSession, opend_cached_names, opend_frame_bars, opend_kline,
    opend_kline_update, opend_names, opend_push_frame, opend_snapshot_page,
)

from .depth import DepthFeed
from .hour_bars import aggregate_hours, hour_bucket, is_us_hour
from .market_flow import option_profile, quote_result
from . import opend_history, opend_options
from .opend_wire import pack_snapshot
from .opend_connection import connect_quote_context
from .opend_chips import ChipPages, request_page
from .market_data import QuotePermissionError
from .stock_search import search_directory

ET = ZoneInfo('America/New_York')
CN_TZ = ZoneInfo('Asia/Shanghai')
HOST = os.getenv('OPEND_HOST','host.docker.internal')
PORT = int(os.getenv('OPEND_PORT','11111'))
MAX_STREAMS = int(os.getenv('MAX_ACTIVE_STREAMS','32'))
PERIODS = {'1m': 'K_1M', '5m': 'K_5M', '15m': 'K_15M', '30m': 'K_30M', '60m': 'K_60M', '120m': 'K_120M', '240m': 'K_240M', '1d': 'K_DAY', '1w': 'K_WEEK', '1mo': 'K_MON'}


def subscription_key(key):
    return key[0], opend_kline(key[0], key[1])


def push_matches(key, symbol, period):
    return key[0] == symbol and opend_kline(key[0], key[1]) == PERIODS[period]


def period_from_push(value):
    label=str(value).replace('K_','').lower()
    return label if label in PERIODS else {'day':'1d','week':'1w','mon':'1mo'}.get(label)

def frame_to_bars(frame, symbol):
    return opend_frame_bars(frame, symbol, opend_history._parse_time)


class OpenDMarket(OpenDQuoteSession):
    source_id = 'opend'
    adjustments = ('none', 'qfq', 'hfq')
    live_adjustments = ('qfq',)

    bar_label = os.getenv('OPENING_RANGE_BAR_LABEL', 'end')
    bar_profiles = {'qfq':'opend-qfq-v1', 'none':'opend-raw-v1', 'hfq':'opend-hfq-v1'}

    def cache_revision(self, symbol, period):
        return f'hours2-{self.bar_label}' if is_us_hour(symbol, period) else ''

    def time_label(self, symbol, period):
        return 'start' if is_us_hour(symbol, period) else self.bar_label

    def __init__(self, connect_db, listeners, on_error=None):
        self.connect_db = connect_db
        self.listeners = listeners
        self.on_error = on_error
        self.sinks = {}
        self.hours_lock = threading.RLock()
        self.native_hours = {}
        self.depth_feed = DepthFeed()
        self.ticker_feed = DepthFeed('TICKER')
        self.ctx = None
        self.lock = threading.RLock()
        self.refreshing_directories = frozenset()
        self.active: dict[tuple[str, str, str], float] = {}
        self.last_error = None
        self.last_request = 0.0
        self.last_activity = time.monotonic()
        self.snapshot_cache: dict[tuple[str, ...], tuple[float, list[dict]]] = {}
        self.permission_errors = {}
        self.live_sessions = {}
        self.basis_errors = set()
        self.chip_pages = ChipPages()

    def chip_summary(self, market, offset, limit):
        def fetch(market, offset, limit):
            with self.lock:
                self.rate_limit()
                page = request_page(self.ensure(), market, offset, limit)
                self.last_activity = time.monotonic()
                return page
        return self.chip_pages.get(market, offset, limit, fetch)

    def ensure(self):
        if self.ctx is not None:
            return self.ctx
        from moomoo import OpenQuoteContext, CurKlineHandlerBase, RET_OK, SysConfig
        rsa_file = os.getenv('OPEND_RSA_FILE', '')
        if rsa_file:
            SysConfig.enable_proto_encrypt(True)
            SysConfig.set_init_rsa_file(rsa_file)
        bridge = self
        class Handler(CurKlineHandlerBase):
            def on_recv_rsp(self, rsp_pb):
                if getattr(getattr(rsp_pb, 'DESCRIPTOR', None), 'full_name', '') == 'Qot_UpdateKL.Response':
                    return bridge._receive_update(rsp_pb)
                ret, data = super().on_recv_rsp(rsp_pb)
                if ret == RET_OK:
                    opend_push_frame(bridge, rsp_pb, data, sys.modules[__name__], opend_history._parse_time)
                return ret, data
        self.ctx = connect_quote_context(OpenQuoteContext,host=HOST,port=PORT,is_encrypt=bool(rsa_file))
        self.ctx.set_handler(Handler())
        self.last_error = None
        return self.ctx

    def _receive_update(self, message):
        from moomoo.common.constant import KLType
        from moomoo.common.utils import merge_qot_mkt_stock_str
        from pandas import DataFrame

        status, detail, update = opend_kline_update(message.SerializePartialToString())
        if status:
            return status, detail
        market, code, period = update.metadata
        valid, kind = KLType.to_string(period)
        if not valid:
            return -1, 'kline push error kltype'
        symbol = merge_qot_mkt_stock_str(market, code)
        columns = update.columns(symbol, kind)
        frame = DataFrame(columns) if len(update) else DataFrame(columns=list(columns))
        update.deliver(symbol, kind, self, opend_history._parse_time)
        return 0, frame

    def depth(self, symbol):
        return self.depth_feed.read(symbol)

    def ticks(self, symbol):
        return self.ticker_feed.read_ticks(symbol)

    def option_profile(self, symbol, expiry):
        with self.lock:
            ctx = self.ensure()
            if expiry:
                return {'rows': option_profile(ctx, symbol, expiry, self.rate_limit)}
            self.rate_limit()
            dates = opend_options.market_expirations(ctx, symbol, quote_result)
            today = datetime.now(ET).date().isoformat()
            return {'expirations': sorted({day for day in dates if day >= today})}

    def search_symbols(self, query, limit=12, market='CN'):
        return search_directory(self, self.connect_db, query, limit, market)

    def cached_names(self, symbols):
        return opend_cached_names(self, symbols, time)

    def names(self, symbols):
        return opend_names(self, symbols, time)
