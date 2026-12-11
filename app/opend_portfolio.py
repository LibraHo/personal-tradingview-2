"""Read positions, orders and buying power and USD account balances on the authorized OpenD connection."""
from nasmarket_scan_native import (opend_capacity_page, opend_capacity_request,
                                   opend_fills_page, opend_fills_request,
                                   opend_funds_page, opend_funds_request,
                                   opend_orders_page, opend_orders_request,
                                   opend_positions_page, opend_positions_request)

from . import opend_accounts
from .broker_provider import BrokerRejected
from .opend_wire import pack_quote


def _pack_positions(*, environment, account, market, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetPositionList_pb2 import Request
    body = opend_positions_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1])
    return pack_quote(body, Request, ProtoId.Trd_GetPositionList, conn_id)


def _pack_fills(*, environment, account, market, interval, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    if interval is None:
        from moomoo.common.pb.Trd_GetOrderFillList_pb2 import Request
        proto = ProtoId.Trd_GetOrderFillList
    else:
        from moomoo.common.pb.Trd_GetHistoryOrderFillList_pb2 import Request
        proto = ProtoId.Trd_GetHistoryOrderFillList
    body = opend_fills_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1], interval)
    return pack_quote(body, Request, proto, conn_id)


def fills(ctx, account, environment, interval=None):
    account, market = opend_accounts.authorized(ctx, account, environment)
    if interval is not None:
        from moomoo.common.utils import normalize_start_end_date
        status, detail, first, last = normalize_start_end_date(*interval, 90)
        if status:
            raise BrokerRejected(str(detail)[:600])
        interval = first or '', last or ''
    return _query(ctx, account, environment, market, _pack_fills,
                  lambda raw: opend_fills_page(raw, interval is not None), interval=interval)


def _pack_funds(*, environment, account, market, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetFunds_pb2 import Request
    body = opend_funds_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1])
    return pack_quote(body, Request, ProtoId.Trd_GetFunds, conn_id)


def _pack_orders(*, environment, account, market, refresh, conn_id, order_id=None):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetOrderList_pb2 import Request
    body = opend_orders_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1], refresh, order_id)
    return pack_quote(body, Request, ProtoId.Trd_GetOrderList, conn_id)


def _pack_capacity(*, environment, account, market, security_market, order, code, order_id, conn_id):
    from moomoo.common.constant import (Market, OrderType, ProtoId, QOT_MARKET_TO_TRD_SEC_MARKET_MAP,
                                        Session, SubAccType, TrdEnv, TrdMarket)
    from moomoo.common.pb.Trd_GetMaxTrdQtys_pb2 import Request
    valid, session = Session.to_number(order['session'])
    if not valid:
        return -1, session, None, 0, 0
    body = opend_capacity_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1],
                                  QOT_MARKET_TO_TRD_SEC_MARKET_MAP.get(Market.to_number(security_market)[1], 0),
                                  SubAccType.to_number(SubAccType.JP_GENERAL)[1], OrderType.to_number(order['order_type'])[1],
                                  code, order['reference_price'], session, order_id)
    return pack_quote(body, Request, ProtoId.Trd_GetMaxTrdQtys, conn_id)


def _query(ctx, account, environment, market, pack, decode, **options):
    query = ctx._get_sync_query_processor(pack, lambda pb: decode(pb.SerializePartialToString()))
    status, detail, rows = query(account=account, environment=environment, market=market,
                                 conn_id=ctx.get_sync_conn_id(), **options)
    if status:
        raise BrokerRejected(str(detail)[:600])
    return rows


def positions(ctx, account, environment):
    account, market = opend_accounts.authorized(ctx, account, environment)
    return _query(ctx, account, environment, market, _pack_positions, opend_positions_page)


def funds(ctx, account, environment):
    account, market = opend_accounts.authorized(ctx, account, environment)
    return _query(ctx, account, environment, market, _pack_funds, opend_funds_page)


def orders(ctx, account, environment, refresh):
    account, market = opend_accounts.authorized(ctx, account, environment)
    return selected_orders(ctx, account, environment, market, refresh)


def selected_orders(ctx, account, environment, market, refresh, order_id=None):
    # The SDK checks the selected account again immediately before listing orders.
    status, detail = ctx._check_trd_env(environment)
    if status:
        raise BrokerRejected(str(detail)[:600])
    status, detail, account = ctx._check_acc_id(environment, account)
    if status:
        raise BrokerRejected(str(detail)[:600])
    return _query(ctx, account, environment, market, _pack_orders, opend_orders_page, refresh=refresh, order_id=order_id)


def capacity(ctx, order, order_id):
    environment = order['env']
    account, _ = opend_accounts.authorized(ctx, int(order['acc_id']), environment)
    status, detail = ctx._split_stock_code(order['code'])
    if status:
        raise BrokerRejected(str(detail)[:600])
    security_market, code = detail
    market = ctx._get_trd_market_from_market(security_market, environment, ctx._OpenTradeContextBase__trd_category)
    return _query(ctx, account, environment, market, _pack_capacity, opend_capacity_page,
                  security_market=security_market, code=code, order=order, order_id=order_id)
