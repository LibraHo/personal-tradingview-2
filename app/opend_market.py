"""OpenD adapter for normalized market data and live subscriptions."""
import os
import threading
import time
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    OpenDQuoteSession, opend_frame_bars, opend_kline, opend_periods,
    opend_kline_update, opend_push_frame, opend_snapshot_page,
    subscription_key, push_matches, period_from_push,
)

from .depth import DepthFeed
from . import opend_history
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
PERIODS = opend_periods()


def frame_to_bars(frame, symbol):
    return opend_frame_bars(frame, symbol, opend_history._parse_time)


class OpenDMarket(OpenDQuoteSession):
    source_id = 'opend'
    adjustments = ('none', 'qfq', 'hfq')
    live_adjustments = ('qfq',)

    bar_label = os.getenv('OPENING_RANGE_BAR_LABEL', 'end')
    bar_profiles = {'qfq':'opend-qfq-v1', 'none':'opend-raw-v1', 'hfq':'opend-hfq-v1'}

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
                    opend_push_frame(bridge, rsp_pb, data, opend_history._parse_time)
                return ret, data
        self.ctx = connect_quote_context(OpenQuoteContext,host=HOST,port=PORT,is_encrypt=bool(rsa_file))
        self.ctx.set_handler(Handler())
        self.last_error = None
        return self.ctx

    def depth(self, symbol):
        return self.depth_feed.read(symbol)

    def ticks(self, symbol):
        return self.ticker_feed.read_ticks(symbol)

    def search_symbols(self, query, limit=12, market='CN'):
        return search_directory(self, self.connect_db, query, limit, market)
