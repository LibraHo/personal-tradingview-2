"""Submit one order command on the existing authenticated trade connection."""
from nasmarket_scan_native import (opend_lock_accepted, opend_lock_request, opend_modify_page, opend_modify_request, opend_place_page,
                                   opend_place_request, opend_placed_order)

from . import opend_accounts, opend_portfolio
from .broker_provider import BrokerRejected, BrokerUncertain
from .opend_wire import pack_quote


def _pack_lock(*, conn_id, body):
    from moomoo.common.constant import ProtoId
    from moomoo.common.pb.Trd_UnlockTrade_pb2 import Request
    return pack_quote(body, Request, ProtoId.Trd_UnlockTrade, conn_id)


def set_lock(ctx, password, unlock):
    if unlock:
        if ctx._check_trd_env('REAL')[0]:
            return True
        if password is None:
            return False
    if not ctx._OpenTradeContextBase__last_acc_list and opend_accounts.supported(ctx):
        try:
            opend_accounts.accounts(ctx)
        except BrokerRejected:
            return False
        # The SDK accepts the first real account after a single refresh, including an empty reply.
        if not ctx._get_default_acc_id('REAL'):
            return False
    elif ctx._check_acc_id('REAL', 0)[0]:
        return False

    def acknowledge(reply):
        return (0 if opend_lock_accepted(reply.SerializePartialToString()) else -1), '', None

    send = ctx._get_sync_query_processor(_pack_lock, acknowledge)
    from moomoo.common.constant import SecurityFirm
    firm = SecurityFirm.to_number(ctx._OpenTradeContextBase__security_firm)[1]
    body = opend_lock_request(unlock, str(password) if unlock else '', firm)
    status, _, _ = send(conn_id=ctx.get_sync_conn_id(), body=body)
    if status:
        return False
    ctx._ctx_unlock = (password, None) if unlock else None
    if unlock:
        ctx._OpenTradeContextBase__check_acc_sub_push()
    return True


def _pack_modify(*, conn_id, account, market, environment, cancel, order, trail):
    from moomoo.common import utils
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_ModifyOrder_pb2 import Request
    serial = utils.get_unique_id32()

    def optional_price(key):
        value = order.get(key)
        return None if value is None else float(value)

    body = opend_modify_request(conn_id, serial, TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1],
                                cancel, str(order['order_id']), float(order['qty']), float(order['price']),
                                optional_price('aux_price'), trail, optional_price('trail_value'), optional_price('trail_spread'))
    return pack_quote(body, Request, ProtoId.Trd_ModifyOrder, conn_id, serial)


def _authorize(ctx, order):
    try:
        return opend_accounts.authorized(ctx, order['acc_id'], order['trd_env'])
    except BrokerRejected as error:
        raise BrokerUncertain(str(error)[:400]) from error


def modify(ctx, order, cancel):
    from moomoo.common.constant import TrailType
    account, market = _authorize(ctx, order)
    if not order['order_id']:
        raise BrokerUncertain('ERROR. the type of order_id param is wrong ')
    trail = order.get('trail_type')
    if trail is not None:
        valid, trail = TrailType.to_number(trail)
        if not valid:
            raise BrokerUncertain('ERROR. the type of trail_type param is wrong ')
    query = ctx._get_sync_query_processor(_pack_modify, lambda pb: opend_modify_page(pb.SerializePartialToString()))
    status, detail, rows = query(conn_id=ctx.get_sync_conn_id(), account=account, market=market,
                                 environment=order['trd_env'], cancel=cancel, order=order, trail=trail)
    if status:
        raise BrokerUncertain(str(detail)[:400])
    return rows


def _pack_place(*, conn_id, environment, account, market, security_market, order, code):
    from moomoo.common import utils
    from moomoo.common.constant import (Market, OrderType, ProtoId, QOT_MARKET_TO_TRD_SEC_MARKET_MAP, Session,
                                        SubAccType, TimeInForce, TrailType, TrdEnv, TrdMarket, TrdSide)
    from moomoo.common.pb.Trd_PlaceOrder_pb2 import Request
    serial = utils.get_unique_id32()
    valid, tif = TimeInForce.to_number(order['time_in_force'])
    if not valid:
        return -1, tif, None, 0, 0
    trail = order.get('trail_type')
    if trail is not None:
        valid, trail = TrailType.to_number(trail)
        if not valid:
            return -1, trail, None, 0, 0
    valid, session = Session.to_number(order['session'])
    if not valid:
        return -1, session, None, 0, 0
    body = opend_place_request(conn_id, serial, TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1],
                               SubAccType.to_number(SubAccType.JP_GENERAL)[1],
                               QOT_MARKET_TO_TRD_SEC_MARKET_MAP.get(Market.to_number(security_market)[1], 0),
                               TrdSide.to_number(order['trd_side'])[1], OrderType.to_number(order['order_type'])[1],
                               code, float(order['qty']), float(order['price']), tif, session, order['remark'],
                               order.get('aux_price'), trail, order.get('trail_value'), order.get('trail_spread'))
    return pack_quote(body, Request, ProtoId.Trd_PlaceOrder, conn_id, serial)


def place(ctx, order):
    from moomoo.common.err import make_wrong_type_msg, make_wrong_value_msg_utf8_len_le
    account, authorized_market = _authorize(ctx, order)
    environment = order['trd_env']
    status, detail = ctx._split_stock_code(order['code'])
    if status:
        raise BrokerUncertain(str(detail)[:400])
    remark = order['remark']
    if remark is not None:
        if not isinstance(remark, str):
            raise BrokerUncertain(make_wrong_type_msg('remark', 'str'))
        if len(remark.encode('utf-8')) > 64:
            raise BrokerUncertain(make_wrong_value_msg_utf8_len_le('remark', 64))
    security_market, code = detail
    market = ctx._get_trd_market_from_market(security_market, environment, ctx._OpenTradeContextBase__trd_category)
    query = ctx._get_sync_query_processor(_pack_place, lambda pb: opend_place_page(pb.SerializePartialToString()))
    status, detail, order_id = query(conn_id=ctx.get_sync_conn_id(), environment=environment, account=account,
                                     market=market, security_market=security_market, code=code, order=order)
    if status:
        raise BrokerUncertain(str(detail)[:400])

    def lookup(identifier):
        try:
            return opend_portfolio.selected_orders(ctx, account, environment, authorized_market, False, identifier)
        except BrokerRejected:
            return []
    return opend_placed_order(order_id, lookup)
