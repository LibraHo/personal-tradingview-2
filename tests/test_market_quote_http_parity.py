"""Replay public quote endpoints with isolated provider responses and record routing calls."""
import asyncio
from contextlib import ExitStack
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from app import main
from test_history_request_parity import old_market


def outcome(fn, *args):
    try:
        return fn(*args)
    except HTTPException as exc:
        return exc.status_code, exc.detail
    except Exception as exc:
        return type(exc).__name__, str(exc)


def replay(module, response):
    events = []
    def read(*args):
        events.append(('read', args))
        if isinstance(response, Exception):
            raise response
        return response

    def for_market(symbol, capability):
        events.append(('route', symbol, capability))
        def feature(name):
            events.append(('feature', name))
            if response == 'unavailable':
                raise ValueError('capability unavailable')
            return read
        provider = SimpleNamespace(source_id='provider-' + symbol[:2])
        return SimpleNamespace(provider=provider, feature=feature)

    results = []
    with ExitStack() as stack:
        stack.enter_context(patch.object(module, 'market_data', SimpleNamespace(for_market=for_market,snapshots=read)))
        stack.enter_context(patch.object(module, 'capital_service', SimpleNamespace(flow=read,vwap=read)))
        for symbol in ('us.spy', 'US.BRK.B', 'US.12', 'SH.600000', 'US.'+'A'*13, 'us.ß'):
            for name, args in [('depth', ()), ('order_flow', ()), ('capital_flow', ('daily',)),
                               ('classified_vwap', (0, 1.5, None, 'out')),
                               ('option_volume_profile', ('2024-02-29',)), ('option_volume_profile', ('2026-02-29',)),
                               ('option_volume_profile', (None,)), ('option_volume_profile', ('2024-2-1',))]:
                results.append(outcome(getattr(module, name), symbol, *args))
        for market in ('US','CN','HK'):
            for q in (' ','上海', '柜'*32,'🙂'*33):
                for limit in (-1,1,12,21,2**70):
                    results.append(outcome(module.search_symbols,q,market,limit))
            for offset,limit in [(0,1),(-1,20),(2,100),(2,101),(2**75,20)]:
                results.append(outcome(module.chip_summary,market,offset,limit))
        def quotes(symbols):
            return asyncio.run(module.quotes(symbols))
        for codes in ('','us.spy,US.spy','US.SPY,SH.600000','bad.A','US.SPY,'*101):
            results.append(outcome(quotes,codes))
    return results,events


class QuoteEndpoints(unittest.TestCase):
    def test_frozen_routes_results_and_errors(self):
        original = old_market()
        for response in ({'rows': [], 'market':'override'}, ([{'price':15}], False),
                         ValueError('行情权限'), OSError('socket unavailable'), 'unavailable'):
            with self.subTest(kind=type(response)):
                old, old_calls = replay(original,response)
                new, new_calls = replay(main,response)
                self.assertEqual(old_calls,new_calls)
                for index, (expected,actual) in enumerate(zip(old,new,strict=True)):
                    self.assertEqual(expected,actual,index)
