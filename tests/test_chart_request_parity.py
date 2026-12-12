"""Replay opening-range caching, chart indicator requests and leased strategy quotes against V1."""
import asyncio
from contextlib import ExitStack, contextmanager
import importlib
import sqlite3
import tempfile
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import AsyncMock, Mock, patch

from app import main
from test_history_request_parity import old_market


class ChartRequestParity(unittest.IsolatedAsyncioTestCase):
    async def test_opening_range_time_cache_and_source_failures(self):
        async def replay(m, symbol):
            day = '2026-11-04'
            times = m.range_times(symbol,day)
            opened = times['open_at']
            stamp = times['confirmed_at']
            events, results = [], []
            provider = SimpleNamespace(bar_label='end',source_id='fixture')
            clock = opened
            source = []
            def fetch(*args):
                events.append(args)
                if isinstance(source, Exception): raise source
                return source
            market = SimpleNamespace(for_market=lambda _: SimpleNamespace(provider=provider), opening_five=fetch)
            with (tempfile.TemporaryDirectory() as folder, patch.object(m,'DB',str(Path(folder)/'fixture.sqlite3')),
                  patch.object(m,'time',SimpleNamespace(time=lambda:clock)),
                  patch.object(m,'fetch_locks',{}),
                  patch.object(m,'scope_for',return_value='fixture'),patch.object(m,'market_data',market)):
                m.init_db()
                endpoint=getattr(m.opening_range,'__wrapped__',m.opening_range)
                for clock, source, label, query in (
                    (opened, [], 'end', day), (stamp+1, [], 'end', None),
                    (stamp+2, [], 'end', day), (stamp+31, [], 'end', day),
                    (stamp+32, [dict(time=stamp,high=100,low=90)], 'end', day),
                    (stamp+931, [], 'end', day), (stamp+932, RuntimeError('offline'), 'end', day),
                    (stamp+933, RuntimeError('offline'), 'start', day),
                    (stamp+934, [dict(time=opened,high=102,low=88)], 'start', day),
                    (stamp+935, [], 'start', '2026-2-9'), (stamp+936, [], 'start', '2099-06-01')):
                    provider.bar_label=label
                    try: result=await endpoint(symbol,query)
                    except m.HTTPException as error: result=error.status_code,error.detail
                    with sqlite3.connect(m.DB) as db:
                        settings = dict(db.execute("SELECT key,value FROM settings WHERE key LIKE 'opening-range.%'"))
                    results.append((result,settings,list(events)))
            return results
        for symbol in ('US.AAPL','SH.600000'):
            self.assertEqual(await replay(old_market(),symbol),await replay(main,symbol))

    async def test_indicator_chart_errors_and_default_adjustment(self):
        async def replay(m):
            out=[]
            for name in ('SMA','chief_resonance','CHIEF_RESONANCE_PANE','unknown'):
                for params in ('{}','null','{"period":1}','{','[]'):
                    for rows in ([],[dict(time=5,open=4,high=6,low=3,close=4,volume=5)],
                                 [dict(time=5,open=4,high=6,low=3,close=None)]):
                        fetch=AsyncMock(return_value=dict(bars=rows,stale=True))
                        with patch.object(m,'bars',fetch):
                            try: result=await m.indicators('US.AAPL','5m','regular',name,params)
                            except m.HTTPException as exc: result=exc.status_code,exc.detail
                            except Exception as exc: result=type(exc).__name__,str(exc)
                        out.append((repr(result),fetch.call_args))
            return out
        self.assertEqual(await replay(old_market()),await replay(main))

    async def test_formula_reads_adjusted_cache_before_worker_slot(self):
        async def replay(m, rows, fail):
            events = []
            slots = asyncio.Semaphore(1)

            @contextmanager
            def prices(symbol, adjustment):
                events.append(('open', symbol, adjustment))
                try:
                    yield
                finally:
                    events.append(('close',))

            def read(key, days, limit):
                events.append(('cache', key, days, limit, slots.locked()))
                return rows

            def worker(code, bars, inputs):
                events.append(('worker', code, bars, inputs, slots.locked()))
                if fail:
                    raise ValueError('invalid input')
                return {'values': [10]}

            request = m.PythonIndicatorRequest(symbol='US.AAPL', adjustment='none', code='result = C')
            with patch.object(m, 'chart_prices', prices), patch.object(m, 'read_bars', read), \
                    patch.object(m, 'python_slots', slots), patch.object(m, 'run_python_indicator', worker):
                try:
                    response = await m.python_indicator(request)
                except m.HTTPException as exc:
                    response = exc.status_code, exc.detail
                return response, events, slots.locked()

        for rows, fail in [([], False), ([{'close': 10}], False), ([{'close': 10}], True)]:
            self.assertEqual(await replay(old_market(), rows, fail), await replay(main, rows, fail))

    async def test_strategy_shared_queues_and_unadjusted_quote_selection(self):
        async def replay(m, case, lease):
            rules=importlib.import_module(m.__package__+'.strategy_rules')
            key=('US.TEST','5m','regular')
            cfg=dict(symbol=key[0],period=key[1],mode=key[2])
            q = asyncio.Queue(1)
            leases={key:(q,0)} if case=='renew' else {(i,): (q,0) for i in range(8)} if case=='full' else {}
            listeners={key:{q}} if case=='renew' else {}
            metadata=dict(live_supported=case!='no live',adjustment='none' if case=='raw feed' else 'forward')
            provider=SimpleNamespace(adjustments=[] if case=='no raw' else ['none'])
            response=dict(bars=[{'time':7,'close':888}],stale=case=='stale')
            fetch=AsyncMock(return_value=response)
            raw=AsyncMock(return_value=dict(stale=case=='stale raw',bars=[
                {'time':8,'close':100},{'time':7,'close':10},{'time':7,'close':11}]))
            if case=='quote error':raw.side_effect=m.HTTPException(503,'fixture quote')
            subscribe=Mock()
            if case=='denied':subscribe.side_effect=m.QuotePermissionError('fixture denied')
            if case=='offline':subscribe.side_effect=RuntimeError('fixture offline')
            compute=Mock(return_value=dict(buy=case!='no signal',sell=False,bar_time=5 if case=='no bar' else 7))
            if case=='bad formula':compute.side_effect=SyntaxError('fixture syntax',('rule',8,9,'unsupported'))
            with ExitStack() as stack:
                for obj,name,value in (
                    (m,'time',SimpleNamespace(time=lambda:1700000000,monotonic=lambda:100)),
                    (m,'market_data',SimpleNamespace(metadata=lambda *a:metadata,for_market=lambda s:SimpleNamespace(provider=provider))),
                    (m,'strategy_leases',leases),(m,'listeners',listeners),(m,'streams',SimpleNamespace(subscribe=subscribe)),
                    (m,'stream_connected',lambda k:True),(m,'actual_price_bars',raw),(m,'bars',fetch),
                    (m,'python_slots',asyncio.Semaphore(1)),(rules,'evaluate',compute),(rules,'validate_strategy',lambda v:v)):
                    stack.enter_context(patch.object(obj,name,value))
                try:result=await m.strategy_evaluate(m.StrategyEvaluation(config=cfg,lease=lease))
                except m.HTTPException as e:result=e.status_code,e.detail
                return (result,subscribe.call_args_list,fetch.call_args_list,compute.call_count,raw.call_args_list,
                        [(k,v[1]) for k,v in leases.items()],[(k,len(v)) for k,v in listeners.items()])
        for lease in (True,False):
            for case in ('new','renew','full','denied','offline','bad formula','no live','raw feed','stale',
                         'no raw','quote error','stale raw','no bar','no signal'):
                with self.subTest(lease=lease,case=case):
                    self.assertEqual(await replay(old_market(),case,lease),await replay(main,case,lease))
