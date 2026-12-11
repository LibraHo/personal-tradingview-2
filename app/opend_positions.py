"""Read all US positions from the active SDK trade connection."""
from nasmarket_scan_native import opend_positions_page, opend_positions_request

from . import opend_accounts
from .broker_provider import BrokerRejected
from .opend_wire import pack_quote


def _pack(*, environment, account, market, conn_id):
    from moomoo.common.constant import ProtoId, TrdEnv, TrdMarket
    from moomoo.common.pb.Trd_GetPositionList_pb2 import Request
    body = opend_positions_request(TrdEnv.to_number(environment)[1], account, TrdMarket.to_number(market)[1])
    return pack_quote(body, Request, ProtoId.Trd_GetPositionList, conn_id)


def positions(ctx, account, environment):
    # Account selection may refresh the SDK cache and update its active firm.
    # Use the context's authorized market when constructing the trade header.
    status, detail = ctx._check_trd_env(environment)
    if status:
        raise BrokerRejected(str(detail)[:600])
    if opend_accounts.supported(ctx):
        account, market = opend_accounts.select(ctx, account, environment)
    else:
        status, detail, account, markets = ctx._check_acc_id_and_acc_index(environment, account, 0)
        if status:
            raise BrokerRejected(str(detail)[:600])
        market = markets[0]
    query = ctx._get_sync_query_processor(_pack, lambda pb: opend_positions_page(pb.SerializePartialToString()))
    status, detail, rows = query(account=account, environment=environment, market=market,
                                 conn_id=ctx.get_sync_conn_id())
    if status:
        raise BrokerRejected(str(detail)[:600])
    return rows
