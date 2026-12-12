"""Compare SDK and native context transitions without connecting to any service."""
import os
import subprocess
import sys
import unittest
from importlib.util import find_spec
from threading import RLock
from types import ModuleType, SimpleNamespace
from unittest.mock import Mock, patch


def replay():
    silent = ModuleType('moomoo.common.ft_logger')
    silent.logger, silent.FTLog = Mock(), Mock()
    sys.modules[silent.__name__] = silent
    from moomoo import OpenQuoteContext
    from moomoo.common import open_context_base as sdk
    from app.opend_connection import packet_context

    def observe(cls, state, mode, auto, pending, success):
        lock = RLock()
        trace = []
        def event(name, *data):
            trace.append((name, lock._is_owned(), *data))
        def executor():
            event('executor')
            return SimpleNamespace(close=lambda:event('close executor'))
        def timer(delay, callback):
            event('timer', delay)
            return SimpleNamespace(start=lambda:event('start'), cancel=lambda:event('cancel'))
        ctx = SimpleNamespace(_lock=lock, _status=state, _auto_reconnect=auto,
                              _opend_conn_id=17, _conn_id=19, _reconnect_interval=3,
                              _OpenContextBase__host='localhost', _OpenContextBase__port=1,
                              _reconnect=lambda:None, conn_str=lambda:'fixture', is_encrypt=lambda:True)
        ctx._callback_executor = executor()
        ctx._new_callback_executor = executor
        ctx._reconnect_timer = timer(3,None) if pending else None
        ctx._clear = lambda:sdk.OpenContextBase._clear(ctx)
        ctx._close_callback_executor = lambda:sdk.OpenContextBase._close_callback_executor(ctx)
        ctx._pop_all_req_info = lambda err:event('abort',err)
        ctx._wait_reconnect = lambda *args:event('schedule',*args)
        info = SimpleNamespace(err=sdk.ConnectErr.Ok if success else sdk.ConnectErr.Fail,
                               wait=lambda:event('wait'), msg='', conn_id=33,
                               is_sync=auto, notify_finish=lambda:event('notify'))
        def connect(addr, who, timeout, encrypted, is_sync):
            event('socket',addr,who is ctx,timeout,encrypted,is_sync)
            return 0,info
        ctx._net_mgr = SimpleNamespace(connect=connect, close=lambda conn,reason:event('close',conn,reason))
        code = 0 if success else -7
        ctx._connect_sync = lambda:event('connect') or (0 if pending else code)
        ctx._send_init_connect_sync = lambda:event('init') or (code,'msg')
        ctx.on_api_socket_reconnected = lambda:event('subscribe') or (-1,'msg')
        ctx._init_connect_sync = lambda:event('initialize') or code
        with patch.object(sdk,'Timer',side_effect=timer), patch.object(sdk,'CallbackExecutor',side_effect=executor), \
             patch.object(sdk.FutuConnMng,'remove_conn',side_effect=lambda conn:event('remove',conn)):
            reason = sdk.CloseReason.Close if success else sdk.CloseReason.RemoteClose
            if mode=='close':
                # Compare base close directly since the official quote wrapper uses super().
                if cls is OpenQuoteContext:
                    result=sdk.OpenContextBase.close(ctx,reason)
                else:
                    base=next(base for base in cls.__mro__ if base.__name__=='NativeBase')
                    result=base.close(ctx,reason)
            elif mode=='connected': result=cls.on_connect(ctx,33,info)
            elif mode=='disconnected': result=cls.on_disconnect(ctx,33,reason,'fixture')
            elif mode=='schedule': result=cls._wait_reconnect(ctx,4)
            elif mode=='reconnect': result=cls._reconnect(ctx)
            elif mode=='initialize': result=cls._init_connect_sync(ctx)
            else: result=cls._connect_sync(ctx)
        return (trace, result, ctx._status, ctx._auto_reconnect, ctx._conn_id, ctx._opend_conn_id,
                ctx._reconnect_timer is not None, info.err)

    for state in ('START','CONNECTING','CONNECTED','READY','CLOSING','CLOSED','WAIT_RECONNECT'):
        for mode in ('close','connected','disconnected','schedule','reconnect','initialize','connect'):
            for auto in (False,True):
                for pending in (False,True):
                    if mode=='reconnect' and not pending:
                        continue
                    for success in (False,True):
                        args=(state,mode,auto,pending,success)
                        old=observe(OpenQuoteContext,*args)
                        new=observe(packet_context(OpenQuoteContext),*args)
                        assert old==new,(args,old,new)


class LifecycleProtocol(unittest.TestCase):
    @unittest.skipUnless(find_spec('moomoo'), 'requires official SDK')
    def test_lifecycle_callbacks_and_waiter_lock_boundaries(self):
        result=subprocess.run([sys.executable,__file__,'replay'],capture_output=True,text=True,timeout=30,
                              env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)})
        self.assertEqual(result.returncode,0,result.stderr)


if __name__=='__main__' and sys.argv[1:]==['replay']:
    replay()
