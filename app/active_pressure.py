"""Official Qot_GetTicker/Qot_UpdateTicker on an existing NAS OpenD service."""
import os
import re
import threading
import time

from .depth import DepthFeed

_lock = threading.Lock()
_feeds = {}


def records(page, symbol):
    from moomoo import TickerDirect, TickerType, PushDataType
    from moomoo.common.utils import merge_qot_mkt_stock_str
    if page.retType:
        raise ValueError(page.retMsg)
    sec = page.s2c.security
    if merge_qot_mkt_stock_str(sec.market, sec.code) != symbol:
        raise ValueError("逐笔标的不匹配")
    for row in page.s2c.tickerList:
        yield (row.sequence, row.time, row.price,
               row.hpVolume if row.HasField("hpVolume") else row.volume,
               TickerDirect.to_string2(row.dir), TickerType.to_string2(row.type),
               row.typeSign if row.HasField("typeSign") else None,
               PushDataType.to_string2(row.pushDataType))


class Subscription:
    def __init__(self, symbol, store):
        self.symbol = symbol
        self.store = store
        self.feed = DepthFeed("TICKER")
        self.failed = threading.Event()
        self.lock = threading.Lock()
        self.error = ""
        self.ready = False
        self.last_request = time.monotonic()

    def fail(self, message):
        self.error = str(message)[:220]
        self.failed.set()

    def ingest(self, page):
        with self.lock:
            for seq, stamp, price, qty, direction, kind, sign, source in records(page, self.symbol):
                if source == "BYDISCONN":
                    self.fail("OpenD 断线补发，覆盖有缺口")
                    return
                self.store.add(seq, stamp, price, qty, direction, kind, sign)

    def connect(self):
        import moomoo as mm
        from moomoo.quote.quote_query import TickerQuery
        owner = self

        class Handler(mm.TickerHandlerBase):
            def on_recv_rsp(self, page):
                try:
                    owner.ingest(page)
                    return mm.RET_OK, None
                except Exception as exc:
                    owner.fail(exc)
                    return mm.RET_ERROR, str(exc)

        ctx = self.feed.ensure()
        ctx.set_handler(Handler())
        self.conn_id = ctx.get_sync_conn_id()
        ret, detail = ctx.subscribe([self.symbol], [mm.SubType.TICKER], session=mm.Session.ALL)
        if ret != mm.RET_OK:
            raise ValueError(detail)
        # Same official request as get_rt_ticker, retaining typeSign and int64 sequence.
        query = ctx._get_sync_query_processor(TickerQuery.pack_req, lambda rsp: (rsp.retType, rsp.retMsg, rsp))
        ret, detail, page = query(code=self.symbol, num=1000, conn_id=self.conn_id,
                                  security_firm=ctx.get_security_firm())
        if ret != mm.RET_OK:
            raise ValueError(detail)
        self.ingest(page)
        self.ready = True

    def run(self):
        try:
            self.connect()
            while not self.failed.wait(1):
                if self.feed.ctx.get_sync_conn_id() != self.conn_id:
                    self.fail("OpenD 连接中断")
                if time.monotonic() - self.last_request > 75:
                    break
        except Exception as exc:
            self.fail(exc)
        finally:
            self.feed.close()
            if self.failed.is_set():
                self.failed.wait(0)
                time.sleep(8)
            with _lock:
                if _feeds.get(self.symbol) is self:
                    del _feeds[self.symbol]


def read(symbol, minutes):
    from nasmarket_scan_native import PressureTape
    if not re.fullmatch(r"US\.[A-Z][A-Z0-9.-]{0,11}", symbol) or minutes not in (1, 5):
        return {"error": "仅支持美股正股或 ETF 的 1m / 5m"}
    with _lock:
        feed = _feeds.get(symbol)
        if feed is None:
            if len(_feeds) >= 8:
                return {"error": "逐笔订阅已达本服务上限"}
            feed = _feeds[symbol] = Subscription(symbol, PressureTape())
            threading.Thread(target=feed.run, daemon=True).start()
        feed.last_request = time.monotonic()
    with feed.lock:
        if feed.error or not feed.ready:
            return {"error": feed.error or "等待官方逐笔快照与订阅确认"}
        return {"bars": feed.store.bars(minutes), "coverage": feed.store.coverage(),
                "session": "ALL", "source": "OpenD TICKER"}
