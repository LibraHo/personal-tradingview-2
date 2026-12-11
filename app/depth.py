"""On-demand US book snapshots. No trading context, no overnight recording."""
import os
import threading
import time
from datetime import datetime
from zoneinfo import ZoneInfo

from . import opend_order_flow
from .market_flow import ticker_rows

from nasmarket_scan_native import (depth_levels as levels, depth_subscribe, depth_idle,
                                   depth_ticks, depth_snapshot, depth_project)


def us_book_timestamp(value):
    if not value or value == 'N/A':
        return None
    try:
        dt = datetime.fromisoformat(str(value))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=ZoneInfo('America/New_York'))
        return dt.timestamp()
    except (ValueError, OSError, OverflowError):
        return None


class DepthFeed:
    def __init__(self, subtype="ORDER_BOOK"):
        self.subtype = subtype
        self.lock = threading.Lock()
        self.ctx = None
        self.subscriptions = {}
        self.cache = {}
        self.states = {}

    def ensure(self):
        if self.ctx is None:
            import moomoo as mm
            rsa = os.getenv('OPEND_RSA_FILE', '')
            if rsa:
                mm.SysConfig.enable_proto_encrypt(True)
                mm.SysConfig.set_init_rsa_file(rsa)
            from .opend_connection import connect_quote_context
            self.ctx = connect_quote_context(mm.OpenQuoteContext,host=os.getenv('OPEND_HOST', 'host.docker.internal'),
                port=int(os.getenv('OPEND_PORT', '11111')), is_encrypt=bool(rsa))
        return self.ctx

    def subscribe(self, ctx, symbol, now, mm):
        def open_subscription():
            session = mm.Session.RTH if self.subtype == 'TICKER' else mm.Session.ALL
            options = {'subscribe_push': False}
            if symbol.startswith('US.') or self.subtype != 'TICKER': options['session'] = session
            ret, data = ctx.subscribe([symbol], [getattr(mm.SubType, self.subtype)], **options)
            if ret != mm.RET_OK:
                raise ValueError('行情订阅失败：' + str(data)[:220])
        depth_subscribe(self.subscriptions, symbol, now, open_subscription)

    def read_ticks(self, symbol):
        import moomoo as mm
        with self.lock:
            now = time.monotonic()
            ctx = self.ensure()
            self.subscribe(ctx, symbol, now, mm)
            return depth_ticks(self.cache, symbol, now, lambda: ticker_rows(ctx, symbol))

    def read(self, symbol):
        import moomoo as mm
        with self.lock:
            now = time.monotonic()
            ctx = self.ensure()
            self.subscribe(ctx, symbol, now, mm)
            def fetch():
                ret, book = opend_order_flow.book(ctx, symbol)
                if ret != mm.RET_OK:
                    raise ValueError('盘口读取失败：' + str(book)[:220])
                return book

            def fetch_state():
                if opend_order_flow.supported(ctx, symbol, 'get_market_state'):
                    ret, state = opend_order_flow.state(ctx, symbol)
                    return state if ret == mm.RET_OK and state is not None else 'UNKNOWN'
                ret, data = ctx.get_market_state([symbol])
                return str(data.iloc[0]['market_state']) if ret == mm.RET_OK and len(data) else 'UNKNOWN'

            def project(book, state):
                return depth_project(symbol, book, state, time.time, us_book_timestamp)

            return depth_snapshot(self.cache, self.states, symbol, now, fetch, fetch_state, project)

    def cleanup(self):
        with self.lock:
            if self.ctx is None:
                return
            import moomoo as mm
            now = time.monotonic()
            idle = depth_idle(self.subscriptions, now)
            for symbol in idle:
                ret, _ = self.ctx.unsubscribe([symbol], [getattr(mm.SubType, self.subtype)])
                if ret == mm.RET_OK:
                    self.subscriptions.pop(symbol, None)
                    self.cache.pop(symbol, None)
                    self.states.pop(symbol, None)
            if self.ctx is not None and not self.subscriptions:
                self.ctx.close()
                self.ctx = None

    def close(self):
        with self.lock:
            if self.ctx is not None:
                self.ctx.close()
            self.ctx = None
            self.subscriptions.clear()
            self.cache.clear()
            self.states.clear()
