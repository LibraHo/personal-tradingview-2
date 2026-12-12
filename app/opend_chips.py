"""OpenD transport for Qot_StockScreen (3252)."""
import threading
import time

from nasmarket_scan_native import (StockScreenCache, stock_screen_fill as fill_request,
                                   stock_screen_key, stock_screen_object, stock_screen_page,
                                   stock_screen_request)

from .opend_wire import pack_quote


def chip_page(response, market):
    if hasattr(response, 'SerializePartialToString'):
        return stock_screen_page(response.SerializePartialToString(), market)
    return stock_screen_object(response, market)


def request_page(ctx, market, offset, limit):
    from moomoo.common.pb.Qot_StockScreen_pb2 import Request
    from moomoo.quote.quote_query import ProtoId

    def pack(conn_id):
        return pack_quote(stock_screen_request(market, offset, limit), Request, ProtoId.Qot_StockScreen, conn_id)

    query = ctx._get_sync_query_processor(pack, lambda response: chip_page(response, market))
    ret, detail, page = query(conn_id=ctx.get_sync_conn_id())
    if ret:
        raise RuntimeError(f'OpenD 筹码汇总不可用：{detail}')
    return page


class ChipPages:
    def __init__(self):
        self.lock = threading.Lock()
        self.native = StockScreenCache()

    def get(self, market, offset, limit, fetch):
        key = stock_screen_key(market, offset, limit)
        with self.lock:
            return self.native.get(*key, time.monotonic, fetch)
