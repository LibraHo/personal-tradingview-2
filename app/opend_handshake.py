"""SDK clock and Protobuf descriptor bindings for the native OpenD handshake."""
from nasmarket_scan_native import opend_handshake_reply, opend_init_body, opend_keep_body, opend_pack_quote


def pack_init(client_ver, client_id, recv_notify, is_encrypt, push_proto_fmt, ai_type=0):
    from moomoo.common import utils
    from moomoo.common.pb.InitConnect_pb2 import Request
    # The SDK accepts integer-like objects and reports exact Protobuf field errors for invalid extensions.
    try:
        body = opend_init_body(client_ver, client_id, recv_notify, bool(is_encrypt), push_proto_fmt, ai_type)
    except (TypeError, ValueError, OverflowError):
        from moomoo.quote.quote_query import InitConnect
        return InitConnect.pack_req(client_ver, client_id, recv_notify, is_encrypt, push_proto_fmt, ai_type)
    return opend_pack_quote(body, Request, utils.ProtoId.InitConnect, 0, 0, utils)


def unpack_init(response):
    return opend_handshake_reply(response.SerializePartialToString(), True)


def pack_keep(conn_id):
    from moomoo.common import utils
    from moomoo.common.pb.KeepAlive_pb2 import Request
    from moomoo.quote import quote_query
    stamp = int(quote_query.time.time())
    try:
        body = opend_keep_body(stamp)
    except OverflowError:
        # Let the Protobuf descriptor report the out-of-range value from this same clock read.
        message = Request()
        message.c2s.time = stamp
        body = message.SerializeToString()
    return opend_pack_quote(body, Request, utils.ProtoId.KeepAlive, conn_id, 0, utils)


def unpack_keep(response):
    return opend_handshake_reply(response.SerializePartialToString(), False)
