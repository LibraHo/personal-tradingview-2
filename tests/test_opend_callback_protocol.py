"""Offline callback replay against the official SDK for both context types."""
from importlib.util import find_spec
import os
import subprocess
import sys
from threading import Event, RLock, get_ident
from types import SimpleNamespace, ModuleType
import unittest
from unittest.mock import Mock, patch


def replay():
    silent = ModuleType('moomoo.common.ft_logger')
    silent.logger, silent.FTLog = Mock(), Mock()
    sys.modules[silent.__name__] = silent
    from moomoo import OpenQuoteContext, OpenSecTradeContext
    from moomoo.common import open_context_base as sdk
    from app.opend_connection import packet_context, _start_callbacks, _callbacks, _callbacks_lock

    def observe(cls,state,case):
        lock=RLock()
        ctx=SimpleNamespace(_status=state,_lock=lock,_push_handler_time_warn=2,conn_str=lambda:'fixture')
        events=[]
        def receive(pb,proto):
            events.append((pb,proto,lock._is_owned()))
            if case=='fail': raise ValueError('fixture callback')
        ctx._handler_ctx=SimpleNamespace(recv_func=receive) if case!='empty' else None
        clock=iter([10.,12.25 if case=='slow' else 10.2])
        with patch.object(sdk,'time',SimpleNamespace(time=lambda:next(clock))),patch.object(sdk,'logger') as logger:
            cls.packet_callback(ctx,3007,81,'quote')
            return events,[(msg.args[0],bool(msg.kwargs.get('exc_info'))) for msg in logger.warning.call_args_list]

    def fifo(cls,native,abort):
        trace=[]
        blocked,release,drained=Event(),Event(),Event()
        caller=get_ident()
        executor=_start_callbacks(sdk) if native else sdk.CallbackExecutor()
        if native:
            with _callbacks_lock:
                thread=next(t for t,q in _callbacks.items() if q is executor)
        else: thread=executor._thread
        def dispatch(proto,serial_no,rsp_pb):
            trace.append((proto,serial_no,rsp_pb,get_ident()!=caller))
            if serial_no==1:
                blocked.set()
                assert release.wait(3)
            if serial_no==550:
                drained.set()
        ctx=SimpleNamespace(_callback_executor=executor,packet_callback=dispatch)
        try:
            for i in range(1,551):
                cls.handle_push(ctx,98,3007,i,('batch',i),
                                sdk.PacketErr.Disconnect if i%11==0 and i<550 else sdk.PacketErr.Ok,'')
            assert blocked.wait(3)
            if abort:
                executor.close()
            release.set()
            if not abort:
                assert drained.wait(3)
        finally:
            release.set()
            executor.close()
            thread.join(4)
        assert not thread.is_alive()
        assert len(trace)==(1 if abort else 501), len(trace)
        return trace

    from moomoo.common import handler_context as handlers
    from nasmarket_scan_native import OpenDHandlers
    def handlers_trace(create, gate):
        calls=[]
        def running():
            calls.append('ready')
            return gate
        context=create(running)
        reference=handlers.HandlerContext(None)
        assert context.set_handler(object())==-1
        for code,entry in reference._handler_table.items():
            def callback(self,payload,code=code): calls.append((code,payload))
            custom=type('FixtureHandler',(entry['type'],),{'on_recv_rsp':callback})()
            assert context.set_handler(custom)==0
            context.recv_func('payload',code)
        with patch.object(handlers.RspHandlerBase,'on_recv_rsp',lambda _,v:calls.append(('unknown',v))):
            context.recv_func('fallback',98765)
        return calls
    for gate in (False,True):
        assert handlers_trace(handlers.HandlerContext,gate)==handlers_trace(lambda cb:OpenDHandlers(handlers,cb),gate)
    for factory in (OpenQuoteContext,OpenSecTradeContext):
        new=packet_context(factory)
        for state in ('START','CONNECTING','CONNECTED','READY','CLOSING','CLOSED','WAIT_RECONNECT'):
            for case in ('normal','empty','slow','fail'):
                assert observe(factory,state,case)==observe(new,state,case),(state,case)
        for abort in (False,True):
            assert fifo(factory,False,abort)==fifo(new,True,abort)

    # The process must also finish if an idle, non-daemon callback worker is still open.
    _start_callbacks(sdk)


class CallbackReplay(unittest.TestCase):
    @unittest.skipUnless(find_spec('moomoo'), 'requires official SDK')
    def test_worker_queue_dispatch_and_close(self):
        result=subprocess.run([sys.executable,__file__,'replay'],capture_output=True,text=True,timeout=25,
                              env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)})
        self.assertEqual(result.returncode,0,result.stderr)


if __name__=='__main__' and sys.argv[1:]==['replay']:
    replay()
