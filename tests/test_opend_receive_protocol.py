"""Replay inbound SDK callbacks and local request completion without creating a socket."""
import importlib.util
import os
import subprocess
import sys
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch


def replay():
    logger = ModuleType('moomoo.common.ft_logger')
    logger.logger, logger.FTLog = Mock(), Mock()
    sys.modules[logger.__name__] = logger
    from moomoo import OpenQuoteContext, OpenSecTradeContext
    from moomoo.common import open_context_base as sdk, utils
    from app.opend_connection import packet_context

    cls = packet_context(OpenQuoteContext)
    assert issubclass(cls,OpenQuoteContext) and cls is packet_context(OpenQuoteContext)
    assert packet_context(OpenSecTradeContext).__name__ == OpenSecTradeContext.__name__
    fake = lambda **kw: None
    assert packet_context(fake) is fake
    old = sdk.OpenContextBase._handle_recv
    new = cls._handle_recv
    manager = utils.FutuConnMng
    conn = 615
    count = 0

    def outcome(method, packets, encrypted, reply_protocol=sdk.ProtoId.KeepAlive):
        log = []
        def receipt(err,msg,pb):
            return err.name, (type(msg).__name__, str(msg)), pb.SerializePartialToString() if pb is not None else None
        def deliver(kind,**fields):
            log.append((kind,fields['conn_id'],fields['proto_id'],fields['serial_no'],
                        *receipt(fields['err'],fields['msg'],fields['rsp_pb'])))
        sync = SimpleNamespace(is_sync=True)
        sync.notify_finish = lambda:log.append(('notify',*receipt(sync.err,sync.msg,sync.rsp)))
        lookup = {sdk.ProtoInfo(reply_protocol,n): (sync if n==7 else SimpleNamespace(is_sync=False)) for n in (7,8)}
        ctx=SimpleNamespace(_opend_conn_id=conn,_conn_id=1,_recv_buf=bytearray(),_req_map=lookup,_last_recv_time=None,
                            is_encrypt=lambda: encrypted,conn_str=lambda:'fixture',handle_packet=lambda **kw:deliver('reply',**kw),
                            handle_push=lambda **kw:deliver('push',**kw))
        with patch.object(sdk,'time',SimpleNamespace(time=lambda:150.5)):
            for packet in packets:
                ctx._recv_buf.extend(packet)
                try:method(ctx)
                except Exception as exc:
                    log.append(('exception',type(exc).__name__,str(exc)))
                log.append(('buffer',bytes(ctx._recv_buf),sorted(lookup),ctx._last_recv_time))
        return log

    for encrypted,iv in ((False,None),(True,None),(True,'abcdef0123456789')):
        for keylen in (16,24,32):
            info={'conn_key':'x'*keylen,'conn_iv':iv}
            with patch.dict(manager.All_Conn_Dict,{conn:info}),patch.object(manager,'is_conn_encrypt',return_value=encrypted):
                for fmt in (utils.ProtoFMT.Protobuf,utils.ProtoFMT.Json):
                    with patch.object(utils.SysConfig,'get_proto_fmt',return_value=fmt):
                        frames=[]
                        for protocol,serial in ((sdk.ProtoId.KeepAlive,7),(sdk.ProtoId.KeepAlive,8),
                                                (sdk.ProtoId.Qot_UpdateKL,12),(sdk.ProtoId.KeepAlive,20)):
                            message=type(utils.pb_map[protocol])()
                            message.retType=1
                            message.retMsg='fixture data'
                            ret,_,wire,_,_=utils.pack_pb_req(message,protocol,conn,serial)
                            assert ret==0
                            frames.append(wire)
                        invalid=bytearray(frames[0]);invalid[17]^=1
                        stream=b''.join(frames)
                        for packets in ([stream],[b'',stream[:1],stream[1:43],stream[43:44],stream[44:]],
                                        [stream[:45],stream[45:-2],stream[-2:]],frames,[invalid,*frames[1:]],
                                        [stream[:-11]],[frames[0],frames[0]]):
                            expected=outcome(old,packets,encrypted)
                            if fmt==utils.ProtoFMT.Protobuf:
                                assert not any(row[0]=='exception' for row in expected), expected
                            # All negotiated sessions should use the native cipher.
                            with patch.object(manager,'get_conn_aes_cryptor',side_effect=AssertionError('vendor AES was used')):
                                actual=outcome(new,packets,encrypted)
                            assert actual==expected, (encrypted,iv is not None,keylen,fmt,[(r[0],r[1:3]) for r in actual if r[0]!='buffer'])
                            count+=1
    from google.protobuf.json_format import Parse
    def json_reply(data, protocol, fmt):
        return Parse(data.decode(),type(utils.pb_map[protocol])())
    proto=sdk.ProtoId.KeepAlive
    sample=type(utils.pb_map[proto])()
    sample.retType=1
    with patch.object(utils.SysConfig,'get_proto_fmt',return_value=utils.ProtoFMT.Json), \
         patch.object(manager,'is_conn_encrypt',return_value=False), patch.object(utils,'binary2pb',json_reply):
        wire=utils.pack_pb_req(sample,proto,conn,7)[2]
        expected=outcome(old,[wire],False)
        assert expected[0][0]=='notify' and expected[0][1]=='Ok'
        assert outcome(new,[wire],False)==expected
        count+=1

    proto=sdk.ProtoId.InitConnect
    sample=type(utils.pb_map[proto])()
    sample.retType=1
    reverse=lambda data: bytes(reversed(data))
    with patch.object(utils.SysConfig,'get_proto_fmt',return_value=utils.ProtoFMT.Protobuf), \
         patch.object(utils.SysConfig,'INIT_RSA_FILE','fixture'),patch.object(utils.RsaCrypt,'encrypt',side_effect=reverse):
        wire=utils.pack_pb_req(sample,proto,conn,7)[2]
        for callback in (reverse,RuntimeError('fixture RSA error')):
            with patch.object(utils.RsaCrypt,'decrypt',side_effect=callback):
                expected=outcome(old,[wire],True,proto)
                assert expected[0][0]=='notify'
                assert outcome(new,[wire],True,proto)==expected
                count+=1
    return count


class ReceiveProtocol(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'),'requires official SDK')
    def test_inbound_connection_matches_sdk(self):
        result=subprocess.run([sys.executable,__file__,'replay'],env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)},
                              capture_output=True,text=True)
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertIn('129 streams',result.stdout)


if __name__=='__main__' and sys.argv[1:]==['replay']:
    print(replay(),'streams')
