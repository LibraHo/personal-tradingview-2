"""Submit one order command on the existing authenticated trade connection."""
from nasmarket_scan_native import opend_modify_page, opend_modify_request

from . import opend_accounts
from .broker_provider import BrokerRejected, BrokerUncertain
from .opend_wire import pack_quote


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


def modify(ctx, order, cancel):
    from moomoo.common.constant import TrailType
    try:
        account, market = opend_accounts.authorized(ctx, order['acc_id'], order['trd_env'])
    except BrokerRejected as error:
        raise BrokerUncertain(str(error)[:400]) from error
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
