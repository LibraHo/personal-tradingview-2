"""OpenD transport for the quote shown on the trading ticket."""
from nasmarket_scan_native import opend_security_type, opend_security_type_request, opend_ticket_quotes

from . import opend_order_flow
from .broker_provider import BrokerRejected
from .opend_wire import pack_quote, pack_snapshot


def snapshot(broker, ctx, symbol):
    if not opend_order_flow.supported(ctx, symbol, 'get_market_snapshot'):
        return broker.unpack(ctx.get_market_snapshot([symbol]))
    from moomoo.common.constant import Market, OptionType
    def decode(reply):
        return opend_ticket_quotes(reply.SerializePartialToString(), Market().number_dic, OptionType().number_dic)
    query = ctx._get_sync_query_processor(pack_snapshot, decode)
    status, detail, rows = query(stock_list=[symbol], conn_id=ctx.get_sync_conn_id(), security_firm=ctx.get_security_firm())
    if status:
        raise BrokerRejected(str(detail)[:600])
    return rows


def _pack_type(*, symbol, conn_id, firm):
    from moomoo.common.constant import ProtoId, SecurityFirm
    from moomoo.common.pb.Qot_GetStaticInfo_pb2 import Request
    from moomoo.common.utils import split_stock_str
    status, sec = split_stock_str(symbol)
    if status:
        return status, sec, None, 0, 0
    known, value = SecurityFirm.to_number(firm)
    body = opend_security_type_request(*sec, value if known else None)
    return pack_quote(body, Request, ProtoId.Qot_GetStaticInfo, conn_id)


def security_type(broker, ctx, symbol):
    if not opend_order_flow.supported(ctx, symbol, 'get_stock_basicinfo'):
        basic = broker.unpack(ctx.get_stock_basicinfo(market='US', code_list=[symbol]))
        return basic[0].get('stock_type') if basic else None
    from moomoo.common.constant import SecurityType
    def decode(reply):
        return opend_security_type(reply.SerializePartialToString(), SecurityType().number_dic)
    query = ctx._get_sync_query_processor(_pack_type, decode)
    status, detail, value = query(symbol=symbol, conn_id=ctx.get_sync_conn_id(), firm=ctx.get_security_firm())
    if status:
        raise BrokerRejected(str(detail)[:600])
    return value


def market_state(broker, ctx, symbol):
    if not opend_order_flow.supported(ctx, symbol, 'get_market_state'):
        states = broker.unpack(ctx.get_market_state([symbol]))
        return states[0].get('market_state') if states else None
    status, state = opend_order_flow.state(ctx, symbol)
    if status:
        raise BrokerRejected(str(state)[:600])
    return state
