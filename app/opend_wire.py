"""Packet adapter for Rust OpenD messages on the SDK connection."""
import os

_native_frame = _native_snapshot_request = None
if os.getenv('NAS_MARKET_RUST_QUOTES', '1') != '0':
    try:
        from nasmarket_scan_native import (opend_pack_quote as _native_frame,
                                           opend_snapshot_request as _native_snapshot_request)
    except ImportError:
        pass


def pack_quote(body, request_type, protocol, conn_id, serial=0):
    from moomoo.common import utils
    if _native_frame is None:
        return utils.pack_pb_req(request_type.FromString(body), protocol, conn_id, serial)
    return _native_frame(body, request_type, protocol, conn_id, serial, utils)


def pack_snapshot(stock_list, conn_id, security_firm):
    from moomoo.common.constant import Market, ProtoId, SecurityFirm
    from moomoo.common.pb.Qot_GetSecuritySnapshot_pb2 import Request
    if _native_snapshot_request is None or not stock_list:
        from moomoo.quote.quote_query import MarketSnapshotQuery
        return MarketSnapshotQuery.pack_req(stock_list, conn_id, security_firm)
    known_firm, firm = SecurityFirm.to_number(security_firm)
    error, body = _native_snapshot_request([str(stock) for stock in stock_list], Market().str_dic,
                                           firm if known_firm else None)
    if body is None:
        return -1, error, None, ProtoId.Qot_GetSecuritySnapshot, 0
    return pack_quote(body, Request, ProtoId.Qot_GetSecuritySnapshot, conn_id)
