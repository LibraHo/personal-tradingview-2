"""Read US securities accounts on the trade context's existing connection."""
from nasmarket_scan_native import (
    opend_accounts_page, opend_pack_accounts as _pack, opend_refresh_accounts as _refresh,
    opend_select_account as select, opend_authorized as authorized,
)


def supported(ctx, method='get_acc_list'):
    if getattr(ctx, '_OpenTradeContextBase__trd_mkt', None) != 'US':
        return False
    from moomoo import OpenSecTradeContext
    return (isinstance(ctx, OpenSecTradeContext)
            and getattr(getattr(ctx, method, None), '__func__', None) is getattr(OpenSecTradeContext, method))


def _unpack(ctx, response):
    return opend_accounts_page(response.SerializePartialToString(),
                               ctx._OpenTradeContextBase__security_firm)


def accounts(ctx):
    return _refresh(ctx)[1]
