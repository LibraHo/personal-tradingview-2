"""Option metadata and snapshot volumes over the existing OpenD quote connection."""
from functools import partial

from nasmarket_scan_native import opend_contracts, opend_expirations, opend_options_request, opend_option_snapshot_volumes

from nasmarket_scan_native import broker_option_metadata as fetch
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


def _read_metadata(ctx, symbol, expiry, *, profile):
    from moomoo.common.constant import (ExpirationCycle, IndexOptionType, Market, OptionSettlementMode,
                                       OptionStandardType, OptionType, ProtoId, SecurityType)
    date = None
    if expiry:
        from moomoo.common.utils import normalize_date_format
        from moomoo.common.pb.Qot_GetOptionChain_pb2 import Request
        status, date = normalize_date_format(expiry)
        if status:
            return status, date, None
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
    return query(symbol=symbol, date=date, firm=ctx.get_security_firm(), conn_id=ctx.get_sync_conn_id())


def _read_volumes(ctx, codes):
    from moomoo.common.utils import merge_qot_mkt_stock_str
    def decode(reply):
        return opend_option_snapshot_volumes(reply.SerializePartialToString(), merge_qot_mkt_stock_str)
    query = ctx._get_sync_query_processor(pack_snapshot, decode)
    return query(stock_list=codes, conn_id=ctx.get_sync_conn_id(), security_firm=ctx.get_security_firm())
