"""Option metadata and snapshot volumes over the existing OpenD quote connection."""
from functools import partial

from nasmarket_scan_native import opend_contracts, opend_expirations, opend_options_request, opend_option_snapshot_volumes

from . import opend_order_flow
from .broker_provider import BrokerRejected
from .opend_wire import pack_quote, pack_snapshot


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

    return _read_metadata(ctx, symbol, expiry, profile=False)


def _read_metadata(ctx, symbol, expiry, *, profile):
    from moomoo.common.constant import (ExpirationCycle, IndexOptionType, Market, OptionSettlementMode,
                                       OptionStandardType, OptionType, ProtoId, SecurityType)
    error_type, message_limit = (ValueError, 220) if profile else (BrokerRejected, 600)
    date = None
    if expiry:
        from moomoo.common.utils import normalize_date_format
        from moomoo.common.pb.Qot_GetOptionChain_pb2 import Request
        status, date = normalize_date_format(expiry)
        if status:
            raise error_type(str(date)[:message_limit])
        proto = ProtoId.Qot_GetOptionChain
        labels = {key:enum().number_dic for key,enum in (
            ('market',Market),('stock',SecurityType),('side',OptionType),('index',IndexOptionType),
            ('cycle',ExpirationCycle),('standard',OptionStandardType),('settlement',OptionSettlementMode))}
        def decode(reply):
            return opend_contracts(reply.SerializePartialToString(), labels, profile)
    else:
        from moomoo.common.pb.Qot_GetOptionExpirationDate_pb2 import Request
        proto = ProtoId.Qot_GetOptionExpirationDate
        def decode(reply):
            return opend_expirations(reply.SerializePartialToString())

    query = ctx._get_sync_query_processor(partial(_pack, Request, proto), decode)
    status, message, rows = query(symbol=symbol, date=date, firm=ctx.get_security_firm(), conn_id=ctx.get_sync_conn_id())
    if status:
        raise error_type(str(message)[:message_limit])
    return rows


def market_chain(ctx, symbol, expiry, unpack):
    if expiry and type(expiry) is str and opend_order_flow.supported(ctx, symbol, 'get_option_chain'):
        return _read_metadata(ctx, symbol, expiry, profile=True)
    return unpack(ctx.get_option_chain(symbol, start=expiry, end=expiry))


def market_expirations(ctx, symbol, unpack):
    if opend_order_flow.supported(ctx, symbol, 'get_option_expiration_date'):
        return _read_metadata(ctx, symbol, None, profile=True)
    return [row['strike_time'] for row in unpack(ctx.get_option_expiration_date(symbol))]


def volume_snapshots(ctx, codes, unpack):
    if not codes or not opend_order_flow.supported(ctx, codes[0], 'get_market_snapshot'):
        return unpack(ctx.get_market_snapshot(codes))
    from moomoo.common.utils import merge_qot_mkt_stock_str
    def decode(reply):
        return opend_option_snapshot_volumes(reply.SerializePartialToString(), merge_qot_mkt_stock_str)
    query = ctx._get_sync_query_processor(pack_snapshot, decode)
    status, message, rows = query(stock_list=codes, conn_id=ctx.get_sync_conn_id(),
                                  security_firm=ctx.get_security_firm())
    if status:
        raise ValueError(str(message)[:220])
    return rows
