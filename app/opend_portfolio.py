"""Read positions, orders and USD account balances on the authorized OpenD connection."""
from nasmarket_scan_native import (opend_funds_page, opend_funds_request,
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


def _pack_funds(*, environment, account, market, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetFunds_pb2 import Request
    body = opend_funds_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1])
    return pack_quote(body, Request, ProtoId.Trd_GetFunds, conn_id)


def _pack_orders(*, environment, account, market, refresh, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetOrderList_pb2 import Request
    body = opend_orders_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1], refresh)
    return pack_quote(body, Request, ProtoId.Trd_GetOrderList, conn_id)


def _read(ctx, account, environment, pack, decode, **options):
    # Account selection may refresh the SDK cache and update its active firm.
    # Use the context's authorized market when constructing the trade header.
    status, detail = ctx._check_trd_env(environment)
    if status:
        raise BrokerRejected(str(detail)[:600])
    if opend_accounts.supported(ctx):
        account, market = opend_accounts.select(ctx, account, environment)
    else:
        status, detail, account, markets = ctx._check_acc_id_and_acc_index(environment, account, 0)
        if status:
            raise BrokerRejected(str(detail)[:600])
        market = markets[0]
    if pack is _pack_orders:
        # The SDK checks the selected account again immediately before listing orders.
        status, detail = ctx._check_trd_env(environment)
        if status:
            raise BrokerRejected(str(detail)[:600])
        status, detail, account = ctx._check_acc_id(environment, account)
        if status:
            raise BrokerRejected(str(detail)[:600])
    query = ctx._get_sync_query_processor(pack, lambda pb: decode(pb.SerializePartialToString()))
    status, detail, rows = query(account=account, environment=environment, market=market,
                                 conn_id=ctx.get_sync_conn_id(), **options)
    if status:
        raise BrokerRejected(str(detail)[:600])
    return rows


def positions(ctx, account, environment):
    return _read(ctx, account, environment, _pack_positions, opend_positions_page)


def funds(ctx, account, environment):
    return _read(ctx, account, environment, _pack_funds, opend_funds_page)


def orders(ctx, account, environment, refresh):
    return _read(ctx, account, environment, _pack_orders, opend_orders_page, refresh=refresh)
