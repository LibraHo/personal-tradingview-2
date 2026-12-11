"""Replay market WebSocket sessions and the bar publication path with no upstream connection."""
import ast
import asyncio
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import main


def legacy(bindings):
    root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires frozen chart service')
    source=Path(root)/'app/main.py'
    tree=ast.parse(source.read_text())
    tree.body=[node for node in tree.body if getattr(node,'name','') in ('stream','notify_stream','publish','validate')]
    for node in tree.body:
        node.decorator_list=[]
    env={**vars(main),**bindings}
    exec(compile(tree,str(source),'exec'),env)
    return env


class ChartStreamParity(unittest.IsolatedAsyncioTestCase):
    def test_symbols_periods_and_archived_option_contracts(self):
        frozen=legacy({})['validate']
        for symbol in ('us.spy','US. BRK','US.BRK-B','US.AAPL261218C00150000','US.A1','SH.600000',
                       'SH.BK123','SZ.LIST5','SH.５１２３４５６７','BJ.830001','US.¹','US.ſ'):
            for period in ('1m','240m','1d','1w','bogus'):
                for mode in ('all','extended','regular','bad'):
                    for archive in (False,True):
                        def result(fn):
                            try:return fn(symbol,period,mode,fill_history=archive)
                            except ValueError as e:return (type(e).__name__,str(e))
                        self.assertEqual(result(frozen),result(main.validate),(symbol,period,mode,archive))

    async def test_socket_actions_close_codes_and_listener_cleanup(self):
        async def replay(scenario,previous):
            events=[];listeners={};attempts=0
            class Socket:
                headers={'X-User':'test'} if scenario!='auth' else {}
                query_params={'symbol':'invalid' if scenario=='invalid' else 'us.spy','period':'1m'}
                async def accept(self):
                    events.append('accept')
                    if scenario=='accept': raise RuntimeError('accept failed')
                async def close(self,*,code):events.append(('close',code))
                async def send_json(self,frame):
                    nonlocal attempts
                    events.append(('send',dict(frame)))
                    kind=frame['type']
                    if kind=='bar' and scenario=='send-timeout' and not attempts:
                        attempts+=1
                        raise asyncio.TimeoutError()
                    if kind=='heartbeat' and scenario=='heartbeat-error':raise ValueError('disconnected')
                    if kind=='error' and scenario=='error-frame':raise ConnectionError('error frame failed')
            class Queue:
                def __init__(self,*,maxsize):self.calls=0;events.append(('queue',maxsize))
                async def get(self):
                    self.calls+=1
                    if self.calls==1 and scenario in ('timeout','heartbeat-error'):raise asyncio.TimeoutError()
                    if self.calls==1 and scenario=='cancel':raise asyncio.CancelledError()
                    if self.calls<=2:return {'type':'bar','time':50+self.calls}
                    raise main.WebSocketDisconnect(1001)
            def subscribe(key):
                events.append(('subscribe',key,len(listeners[key])))
                if scenario=='permission':raise main.QuotePermissionError('denied')
                if scenario in ('provider','error-frame'):raise ValueError('provider down')
            async def wait_for(awaitable,*,timeout):
                events.append(('wait',timeout))
                return await awaitable
            def meta(*key):
                events.append(('metadata',key))
                if scenario=='metadata':raise ValueError('bad metadata')
                return dict(live_supported=scenario!='unsupported',provider='local')
            deps=dict(asyncio=SimpleNamespace(to_thread=asyncio.to_thread,TimeoutError=asyncio.TimeoutError,
                                              Queue=Queue,wait_for=wait_for),
                      listeners=listeners,streams=SimpleNamespace(subscribe=subscribe),
                      market_data=SimpleNamespace(metadata=meta),stream_connected=lambda key:False)
            frozen=legacy(deps)
            with patch.dict(os.environ,{'TRUSTED_USER_HEADER':'X-User'}),patch.multiple(main,**deps):
                try:await (frozen['stream'] if previous else main.stream)(Socket())
                except BaseException as error:events.append(('raised',type(error).__name__,str(error)))
            self.assertFalse(any(listeners.values()))
            return events
        for scenario in ('auth','invalid','accept','metadata','unsupported','normal','permission','provider','error-frame',
                         'timeout','send-timeout','heartbeat-error','cancel'):
            with self.subTest(scenario=scenario):
                expected=await replay(scenario,True)
                actual=await replay(scenario,False)
                self.assertEqual(actual,expected)
                if scenario=='normal':self.assertTrue(any(e[0]=='send' and e[1]['type']=='bar' for e in actual))
                if scenario=='permission':self.assertEqual(actual[-1],('close',1008))
                if scenario=='cancel':self.assertEqual(actual[-1][1],'CancelledError')

    async def test_feed_session_filter_and_saturated_listener(self):
        async def replay(mode,period,label,previous):
            key=('US.X',period,mode)
            queue=asyncio.Queue(maxsize=2)
            queue.put_nowait('first');queue.put_nowait('second')
            events=[]
            feed=SimpleNamespace(time_label=lambda *_:label,provider=SimpleNamespace(source_id='live-fixture'))
            def session(stamp,symbol):
                events.append(('session',stamp,symbol))
                return (['pre','regular','post','overnight'][stamp%4],)
            def save(current,rows):events.append(('save',current,rows))
            deps=dict(market_data=SimpleNamespace(for_market=lambda *_:feed),scope_for=lambda *_:'live/none',
                      session_fields=session,listeners={key:{queue}},save_bars=save,row_to_bar=dict)
            frozen=legacy(deps)
            bars=[{'time':t,'provider':'old','close':float(t)} for t in range(1,7)]
            with patch.multiple(main,**deps):
                await (frozen['publish'] if previous else main.publish.__wrapped__)(key,iter(bars))
            return events,[queue.get_nowait() for _ in range(queue.qsize())],bars
        for mode in ('all','regular','extended'):
            for period in ('5m','1d'):
                for label in ('start','end'):
                    with self.subTest(mode=mode,period=period,label=label):
                        expected=await replay(mode,period,label,True)
                        actual=await replay(mode,period,label,False)
                        self.assertEqual(actual,expected)
                        self.assertEqual(len(actual[1]),2)
