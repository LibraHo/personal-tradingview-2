"""Read-only inputs for the order flow and option volume panels."""
from nasmarket_scan_native import ticker_rows as project_ticks, option_volumes

from . import opend_options, opend_order_flow

def quote_result(result):
    ret, data = result
    if ret != 0:
        raise ValueError(str(data)[:220])
    return data.to_dict('records')


def option_profile(ctx, symbol, expiry, rate_limit):
    rate_limit()
    chain = opend_options.market_chain(ctx, symbol, expiry, quote_result)
    def snapshots(codes):
        rate_limit()
        return opend_options.volume_snapshots(ctx, codes, quote_result)

    return option_volumes(chain, snapshots)


def ticker_rows(ctx, symbol):
    if opend_order_flow.supported(ctx, symbol, 'get_rt_ticker'):
        return opend_order_flow.ticks(ctx, symbol)
    rows = quote_result(ctx.get_rt_ticker(symbol, num=1000))
    return project_ticks(rows)
