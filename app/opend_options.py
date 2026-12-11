"""Static option metadata over the broker's existing read-only quote connection."""
from functools import partial

from nasmarket_scan_native import opend_contracts, opend_expirations, opend_options_request

from . import opend_order_flow
from .broker_provider import BrokerRejected
from .opend_wire import pack_quote


def _pack(request, proto, *, symbol, date, firm, conn_id):
    from moomoo.common.constant import SecurityFirm
    from moomoo.common.utils import split_stock_str
    status, security = split_stock_str(symbol)
    if status:
        return status, security, None, 0, 0
    known, number = SecurityFirm.to_number(firm)
    body = opend_options_request(*security, date, number if known else None)
    return pack_quote(body, request, proto, conn_id)


def fetch(broker, ctx, symbol, expiry):
    method = 'get_option_chain' if expiry else 'get_option_expiration_date'
    if not opend_order_flow.supported(ctx, symbol, method):
        if expiry:
            return broker.unpack(ctx.get_option_chain(symbol, start=expiry, end=expiry))
        rows = broker.unpack(ctx.get_option_expiration_date(symbol))
        return sorted({r['strike_time'] for r in rows})

    from moomoo.common.constant import (ExpirationCycle, IndexOptionType, Market, OptionSettlementMode,
                                       OptionStandardType, OptionType, ProtoId, SecurityType)
    date = None
    if expiry:
        from moomoo.common.utils import normalize_date_format
        from moomoo.common.pb.Qot_GetOptionChain_pb2 import Request
        status, date = normalize_date_format(expiry)
        if status:
            raise BrokerRejected(str(date)[:600])
        proto = ProtoId.Qot_GetOptionChain
        labels = {key:enum().number_dic for key,enum in (
            ('market',Market),('stock',SecurityType),('side',OptionType),('index',IndexOptionType),
            ('cycle',ExpirationCycle),('standard',OptionStandardType),('settlement',OptionSettlementMode))}
        def decode(reply):
            return opend_contracts(reply.SerializePartialToString(), labels)
    else:
        from moomoo.common.pb.Qot_GetOptionExpirationDate_pb2 import Request
        proto = ProtoId.Qot_GetOptionExpirationDate
        def decode(reply):
            return opend_expirations(reply.SerializePartialToString())

    query = ctx._get_sync_query_processor(partial(_pack, Request, proto), decode)
    status, message, rows = query(symbol=symbol, date=date, firm=ctx.get_security_firm(), conn_id=ctx.get_sync_conn_id())
    if status:
        raise BrokerRejected(str(message)[:600])
    return rows
