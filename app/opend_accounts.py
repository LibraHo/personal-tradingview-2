"""Read US securities accounts on the trade context's existing connection."""
from nasmarket_scan_native import opend_accounts_page, opend_accounts_request

from .broker_provider import BrokerRejected
from .opend_wire import pack_quote


def supported(ctx):
    if getattr(ctx, '_OpenTradeContextBase__trd_mkt', None) != 'US':
        return False
    from moomoo import OpenSecTradeContext
    return (isinstance(ctx, OpenSecTradeContext)
            and getattr(ctx.get_acc_list, '__func__', None) is OpenSecTradeContext.get_acc_list)


def _pack(user_id, conn_id, trd_category, need_general_sec_acc):
    from moomoo.common.constant import ProtoId, TrdCategory
    from moomoo.common.pb.Trd_GetAccList_pb2 import Request
    _, category = TrdCategory.to_number(trd_category)
    body = opend_accounts_request(user_id, category, need_general_sec_acc)
    return pack_quote(body, Request, ProtoId.Trd_GetAccList, conn_id)


def accounts(ctx):
    def unpack(response):
        return opend_accounts_page(response.SerializePartialToString(),
                                   ctx._OpenTradeContextBase__security_firm)

    query = ctx._get_sync_query_processor(_pack, unpack)
    status, detail, result = query(user_id=ctx.get_login_user_id(), conn_id=ctx.get_sync_conn_id(),
                                  trd_category=ctx._OpenTradeContextBase__trd_category,
                                  need_general_sec_acc=ctx._OpenTradeContextBase__need_general_sec_acc)
    if status:
        raise BrokerRejected(str(detail)[:600])
    cache, rows = result
    ctx._OpenTradeContextBase__last_acc_list = cache
    return rows
