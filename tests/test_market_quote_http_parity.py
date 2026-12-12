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

    def test_status_retry_and_name_batches(self):
        def run(module, cached_result, configured, retry_error):
            events = []

            def route(symbol, cap='history'):
                events.append(('route', symbol, cap))
                provider = bridge if symbol in ('US', 'US.SPY') and cap != 'live' else secondary
                return SimpleNamespace(provider=provider)

            def retry(symbol):
                events.append(('retry', symbol))
                if retry_error:
                    raise ConnectionError('retry interrupted')

            def names(group):
                events.append(('names', group[:]))
                return {group[-1]: '尾项'}

            def cached(group):
                events.append(('cache', group[:]))
                return cached_result

            def batches(codes, capability):
                events.append(('batches', capability, codes[:]))
                return [(SimpleNamespace(provider=provider), group) for provider, group in
                        [(bridge, codes[::2]),(secondary, codes[1::2])] if group]

            bridge = SimpleNamespace(ctx=None if retry_error else object(), retry=retry, cached_names=cached,
                                     fetch_bars=names, permission_errors={k:{'until': t} for k,t in
                                     [('US',21),('CN',22),('expired',20),('older',19)]})
            secondary = SimpleNamespace(names=names, retry=None, last_error='feed', snapshots=1)
            data = SimpleNamespace(for_market=route, batches=batches, configured_providers=lambda: [bridge] if configured else [],
                                   metadata=lambda m: {'live_supported': False,'market':m},
                                   route_identities=lambda: {'US':'bridge','CN':'other'})
            replies = []
            with ExitStack() as stack:
                for name, value in (('bridge',bridge),('streams',SimpleNamespace(active=[1,2],last_error='stream' if configured else '')),
                                    ('market_data',data),('broker_config',lambda:SimpleNamespace(source_id='opend' if retry_error else 'disabled')),
                                    ('time',SimpleNamespace(time=lambda:20))):
                    stack.enter_context(patch.object(module,name,value))
                for market in ('CN','US','HK'):
                    replies.append(outcome(module.status,market))
                for code in ('us.spy','sH.600000','ABC','US.ß'):
                    replies.append(outcome(module.retry_quote,code))
                for codes in ('us.spy,sh.600000,us.spy,us.aapl,sz.000001','US.SPY','bad'):
                    for prefer in (True,False):
                        replies.append(outcome(asyncio.run,module.symbol_names(codes,prefer)))
            return replies, events

        original = old_market()
        for cached in [({'US.SPY':'fixture'},['US.AAPL']), ({},[]), (1,), (1,2,3), None]:
            for configured in (True,False):
                for failure in (False,True):
                    args = cached, configured, failure
                    with self.subTest(cached=cached,configured=configured,failure=failure):
                        self.assertEqual(run(original,*args),run(main,*args))
