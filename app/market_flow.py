"""Read-only inputs for the order flow and option volume panels."""
import math
import os

from . import opend_order_flow

_native_ticks = _native_options = None
if os.getenv('NAS_MARKET_RUST_QUOTES', '1') != '0':
    try:
        from nasmarket_scan_native import ticker_rows as _native_ticks, option_volumes as _native_options
    except ImportError:
        pass


def quote_result(result):
    ret, data = result
    if ret != 0:
        raise ValueError(str(data)[:220])
    return data.to_dict('records')


def option_profile(ctx, symbol, expiry, rate_limit):
    rate_limit()
    chain = quote_result(ctx.get_option_chain(symbol, start=expiry, end=expiry))
    def snapshots(codes):
        rate_limit()
        return quote_result(ctx.get_market_snapshot(codes))

    if _native_options is not None:
        return _native_options(chain, snapshots)
    rows = {}
    contracts = {}
    for item in chain:
        strike = float(item['strike_price'])
        side = str(item['option_type']).lower()
        if math.isfinite(strike) and strike > 0 and side in {'call', 'put'}:
            contracts[item['code']] = (strike, side)
            rows.setdefault(strike, {'strike': strike, 'call': None, 'put': None})
    codes = list(contracts)
    for offset in range(0, len(codes), 400):
        for item in snapshots(codes[offset:offset + 400]):
            contract = contracts.get(item['code'])
            volume = item.get('volume')
            if contract is None or volume is None or not math.isfinite(volume) or volume < 0:
                continue
            strike, side = contract
            rows[strike][side] = (rows[strike][side] or 0) + int(volume)
    return [rows[strike] for strike in sorted(rows)]


def ticker_rows(ctx, symbol):
    if opend_order_flow.supported(ctx, symbol, 'get_rt_ticker'):
        return opend_order_flow.ticks(ctx, symbol)
    rows = quote_result(ctx.get_rt_ticker(symbol, num=1000))
    if _native_ticks is not None:
        return _native_ticks(rows)
    result = []
    for row in rows:
        price, volume = float(row['price']), float(row['volume'])
        if not (math.isfinite(price) and math.isfinite(volume) and price > 0 and volume > 0):
            continue
        turnover = row.get('turnover', price*volume)
        turnover = float(turnover) if turnover is not None else None
        result.append({'sequence': str(row['sequence']), 'time': str(row['time']),
                       'price': price, 'volume': volume, 'direction': str(row['ticker_direction']),
                       'turnover': turnover if turnover is not None and math.isfinite(turnover) else None,
                       'type': str(row.get('type','UNKNOWN'))})
    return result
