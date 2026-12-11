"""Read US securities accounts on the trade context's existing connection."""
from nasmarket_scan_native import opend_accounts_page, opend_accounts_request

from .broker_provider import BrokerRejected
from .opend_wire import pack_quote


def supported(ctx, method='get_acc_list'):
    if getattr(ctx, '_OpenTradeContextBase__trd_mkt', None) != 'US':
        return False
    from moomoo import OpenSecTradeContext
    return (isinstance(ctx, OpenSecTradeContext)
            and getattr(getattr(ctx, method, None), '__func__', None) is getattr(OpenSecTradeContext, method))


def _pack(user_id, conn_id, trd_category, need_general_sec_acc):
    from moomoo.common.constant import ProtoId, TrdCategory
    from moomoo.common.pb.Trd_GetAccList_pb2 import Request
    _, category = TrdCategory.to_number(trd_category)
    body = opend_accounts_request(user_id, category, need_general_sec_acc)
    return pack_quote(body, Request, ProtoId.Trd_GetAccList, conn_id)


def _refresh(ctx):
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
    return cache, rows


def accounts(ctx):
    return _refresh(ctx)[1]


def select(ctx, account, environment):
    from moomoo.common.constant import get_string_by_securityFirm
    from nasmarket_scan_native import opend_account_selection
    cache, _ = _refresh(ctx)
    match = opend_account_selection(cache, account, environment)
    if match is not None:
        return match
    if account:
        raise BrokerRejected(f'ERROR. Nonexisting acc_id {account}!'[:600])
    kind = 'real' if environment == 'REAL' else 'paper'
    firm = get_string_by_securityFirm(ctx._OpenTradeContextBase__security_firm)
    raise BrokerRejected((f'No available {kind} accounts with US market authority in {firm}, please check '
                          f"the input parameters 'security_firm' and 'filter_trdmarket' of {type(ctx).__name__}.")[:600])


def authorized(ctx, account, environment):
    # Account selection may refresh the SDK cache and update its active firm.
    # Use the context's authorized market when constructing the trade header.
    status, detail = ctx._check_trd_env(environment)
    if status:
        raise BrokerRejected(str(detail)[:600])
    if supported(ctx):
        return select(ctx, account, environment)
    status, detail, account, markets = ctx._check_acc_id_and_acc_index(environment, account, 0)
    if status:
        raise BrokerRejected(str(detail)[:600])
    return account, markets[0]
