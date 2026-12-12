"""Compare connection negotiation and heartbeat messages without opening a socket."""
from importlib.util import find_spec
import os
import subprocess
import sys
from threading import RLock
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch


def replay():
    silent = ModuleType('moomoo.common.ft_logger')
    silent.logger, silent.FTLog = Mock(), Mock()
    sys.modules[silent.__name__] = silent
    from moomoo import OpenQuoteContext, OpenSecTradeContext
    from moomoo.common import open_context_base as sdk, utils
    from moomoo.quote import quote_query
    from moomoo.common.pb import InitConnect_pb2 as init, KeepAlive_pb2 as keep
    from app import opend_handshake as wire
    from app.opend_connection import packet_context

    def call(f, *args):
        try:
            return 'ok', f(*args)
        except Exception as exc:
            return type(exc).__name__, str(exc)

    count = 0
    def same(old, new, *args):
        nonlocal count
        a,b=call(old,*args),call(new,*args)
        assert a==b, (old.__name__,type(args[0]).__name__,a[0],b[0])
        count+=1

    for fmt in (utils.ProtoFMT.Protobuf, utils.ProtoFMT.Json):
        for encrypt in (False, True):
            with patch.object(utils.SysConfig,'get_proto_fmt',return_value=fmt), \
                 patch.object(utils,'get_unique_id32',return_value=33), \
                 patch.object(utils.SysConfig,'INIT_RSA_FILE','fixture' if encrypt else ''), \
                 patch.object(utils.RsaCrypt,'encrypt',side_effect=lambda data:bytes(reversed(data))), \
                 patch.object(utils.FutuConnMng,'is_conn_encrypt',return_value=False):
                for client in ('','fixture','测试',17):
                    for version,ai in [(0,0),(999,1),(-1,-1),(2**31,0),(314,'language')]:
                        same(quote_query.InitConnect.pack_req,wire.pack_init,version,client,True,encrypt,fmt,ai)
                for stamp in [-1.99,0,2**31+.75,2**63]:
                    with patch.object(quote_query,'time',SimpleNamespace(time=lambda:stamp)):
                        same(quote_query.KeepAlive.pack_req,wire.pack_keep,17)

    for proto,old,new in [(init,quote_query.InitConnect.unpack_rsp,wire.unpack_init),
                          (keep,quote_query.KeepAlive.unpack_rsp,wire.unpack_keep)]:
        for status in [None,0,-1,17]:
            for with_body in (False,True):
                for variant in ['empty','normal','max']:
                    rsp=proto.Response()
                    if status is not None:rsp.retType=status
                    if variant!='empty':rsp.retMsg='本地回放'
                    if with_body:
                        body=rsp.s2c
                        body.SetInParent()
                        if variant!='empty':
                            if proto is init:
                                body.serverVer=900
                                body.loginUserID=2**64-1
                                body.connID=2**64-1 if variant=='max' else 12
                                body.connAESKey='fixture key'
                                body.keepAliveInterval=3
                                if variant=='max':body.aesCBCiv=''
                            else:body.time=2**63-1 if variant=='max' else -1
                    same(old,new,rsp)

    for factory in (OpenQuoteContext,OpenSecTradeContext):
        cls=packet_context(factory)
        def observe(context,ret,interval):
            lock=RLock()
            ctx=SimpleNamespace(_lock=lock,_ai_type=0,_opend_conn_id=9,_status='CONNECTED',
                                is_encrypt=lambda:True)
            events=[]
            reply={'conn_id':98,'keep_alive_interval':interval,'extra':[]}
            def register(data):
                assert data is not reply and data['extra'] is reply['extra']
                events.append(('ready',lock._is_owned(),ctx._status,ctx._opend_conn_id,
                               ctx._last_keep_alive_time,ctx._last_recv_time,ctx._keep_alive_interval,dict(data)))
            def ask(pack,unpack,**kw):
                events.append(('query',kw))
                return ret,'fixture',reply
            ctx._query_sync=ask
            ctx._query_async=lambda pack,unpack,**kw:(events.append(('heartbeat',kw)) or (ret,'fixture'))
            ctx._handle_init_connect_rsp=lambda data:context._handle_init_connect_rsp(ctx,data)
            with patch.object(sdk,'time',SimpleNamespace(time=lambda:222.25)), \
                 patch.object(sdk.FutuConnMng,'add_conn',side_effect=register), \
                 patch.object(sdk.SysConfig,'get_client_id',return_value=123), \
                 patch.object(sdk.SysConfig,'get_client_ver',return_value='900'):
                result=call(context._send_init_connect_sync,ctx),call(context.keep_alive,ctx)
            return result,events,reply,ctx._status
        for ret in (0,-1):
            for interval in [5,7.5,0,-3,None]:
                assert observe(cls,ret,interval)==observe(factory,ret,interval)
                count+=1
    return count


class Handshake(unittest.TestCase):
    @unittest.skipUnless(find_spec('moomoo'), 'requires official SDK')
    def test_handshake_and_heartbeat_match_sdk(self):
        proc=subprocess.run([sys.executable,__file__,'replay'],capture_output=True,text=True,
                            env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)})
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('164 cases',proc.stdout)


if __name__=='__main__' and sys.argv[1:]==['replay']:
    print(replay(),'cases')
