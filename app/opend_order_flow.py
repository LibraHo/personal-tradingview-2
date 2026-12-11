"""Read-only book and tick queries on the existing OpenD quote connection."""
from functools import partial
import os

_native_request = _native_book = _native_ticks = _native_state = None
if os.getenv('NAS_MARKET_RUST_QUOTES', '1') != '0':
    try:
        from nasmarket_scan_native import (opend_flow_request as _native_request,
                                           opend_book_page as _native_book,
                                           opend_ticker_page as _native_ticks, opend_state_page as _native_state)
    except ImportError:
        pass

from .opend_wire import pack_quote


def supported(ctx, symbol, method):
    if (_native_request is None or type(symbol) is not str
            or not callable(getattr(type(ctx), '_get_sync_query_processor', None))
            or not callable(getattr(type(ctx), 'get_security_firm', None))):
        return False
    from moomoo import OpenQuoteContext
    return getattr(getattr(ctx, method, None), '__func__', None) is getattr(OpenQuoteContext, method)


def _pack(request_type, protocol, *, code, num, conn_id, security_firm):
    from moomoo.common.constant import SecurityFirm
    from moomoo.common.utils import split_stock_str
    status, security = split_stock_str(code)
    if status:
        return status, security, None, 0, 0
    valid_firm, firm = SecurityFirm.to_number(security_firm)
    body = _native_request(*security, num, firm if valid_firm else None)
    return pack_quote(body, request_type, protocol, conn_id)


def _query(ctx, symbol, count, request_type, protocol, project, *labels):
    def unpack(response):
        return project(response.SerializePartialToString(), *labels)

    query = ctx._get_sync_query_processor(partial(_pack, request_type, protocol), unpack)
    status, detail, page = query(code=symbol, num=count, conn_id=ctx.get_sync_conn_id(),
                                 security_firm=ctx.get_security_firm())
    return (status, detail) if status == -1 else (0, page)


def book(ctx, symbol):
    if not supported(ctx, symbol, 'get_order_book'):
        return ctx.get_order_book(symbol, num=60)
    from moomoo.common.constant import Market, OrderBookType, ProtoId
    from moomoo.common.pb.Qot_GetOrderBook_pb2 import Request
    return _query(ctx, symbol, 60, Request, ProtoId.Qot_GetOrderBook, _native_book,
                  Market().number_dic, OrderBookType().number_dic)


def ticks(ctx, symbol):
    from moomoo.common.constant import ProtoId, TickerDirect, TickerType
    from moomoo.common.pb.Qot_GetTicker_pb2 import Request
    status, page = _query(ctx, symbol, 1000, Request, ProtoId.Qot_GetTicker, _native_ticks,
                          TickerDirect().number_dic, TickerType().number_dic)
    if status:
        raise ValueError(str(page)[:220])
    return page


def state(ctx, symbol):
    from moomoo.common.constant import MarketState, ProtoId
    from moomoo.common.pb.Qot_GetMarketState_pb2 import Request
    return _query(ctx, symbol, None, Request, ProtoId.Qot_GetMarketState, _native_state,
                  MarketState().number_dic)
