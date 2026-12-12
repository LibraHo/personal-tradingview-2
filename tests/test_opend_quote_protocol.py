"""Compare watchlist quotes and request bodies with the installed, offline moomoo SDK."""
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import unittest
from types import ModuleType
from unittest.mock import Mock, patch

from app import opend_market


def sdk_replay():
    # Suppress the vendor's file logger in this isolated test process.
    log = ModuleType('moomoo.common.ft_logger')
    log.logger, log.FTLog = Mock(), Mock()
    sys.modules[log.__name__] = log
    from moomoo import OpenQuoteContext, SecurityFirm
    from moomoo.common.pb import Qot_GetSecuritySnapshot_pb2 as pb
    from moomoo.common import utils

    reference = opend_market
    if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
        spec = importlib.util.spec_from_file_location('app._quote_reference', Path(root)/'app/opend_market.py')
        reference = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(reference)

    def message(error=False):
        if error:
            return pb.Response(retType=-1,retMsg='OpenD 快照暂不可用')
        reply = pb.Response(retType=0)
        prices=[(1.005,1.),(102.125,100.),(-1.5,1.),(1.,0.),(float('nan'),1.),(0.,-1.),(1.,float('inf'))]
        for i, (last,prev) in enumerate(prices):
            b=reply.s2c.snapshotList.add().basic
            b.security.market,b.security.code=((11,'BRK.B'),(21,'600000'),(22,'000001'))[i%3]
            b.updateTime='2026-12-01 16:00:00'
            b.curPrice=last
            b.lastClosePrice=prev
            if i%2==0:
                b.name='样本' if i%3 else ''
                b.preMarket.price=0.
                b.afterMarket.changeRate=-2.345
                b.overnight.price=float('nan') if i else 10.25
        return reply

    def run(module, sdk_context=False):
        clock=[100.]
        calls, views, packet_bytes = [], [], []
        failed=[False]
        frames=[]
        class Context:
            def get_market_snapshot(self,codes):
                frames.append(tuple(codes))
                return OpenQuoteContext.get_market_snapshot(self,codes)
            _OpenQuoteContext__security_firm=SecurityFirm.NONE
            def get_security_firm(self):return self._OpenQuoteContext__security_firm
            def get_sync_conn_id(self):return 22
            def _get_sync_query_processor(self,pack,unpack):
                def submit(**kwargs):
                    calls.append((kwargs['stock_list'][:],kwargs['security_firm']))
                    ret,detail,frame,protocol,serial = pack(**kwargs)
                    packet_bytes.append((ret,detail,frame,protocol,serial))
                    if ret:return ret,detail,None
                    return unpack(message(failed[0]))
                return submit
        bridge=module.OpenDMarket(None,{})
        bridge.ensure=lambda:ctx
        bridge.rate_limit=lambda:None
        class SDKContext:
            def get_market_snapshot(self, codes):
                return Context().get_market_snapshot(codes)
        ctx=SDKContext() if sdk_context else Context()
        bridge.last_activity=clock[0]
        with patch.object(utils,'get_unique_id32',return_value=4),patch('time.monotonic',side_effect=lambda:clock[0]):
            for stamp,fail,keys in [(100,False,['US.BRK.B','SH.600000','US.BRK.B']),
                      (114.999,True,['SH.600000','US.BRK.B']), (115,True,['US.BRK.B','SH.600000']),
                      (115,True,['US.NEW']), (116,False,['SH.600000','US.BRK.B']), (132,False,[])]:
                clock[0]=stamp;failed[0]=fail
                try:
                    value=bridge.snapshots(keys)
                except Exception as error:
                    value=(type(error).__name__,str(error))
                views.append((value,bridge.last_error,bridge.last_activity))
        return views,calls,packet_bytes,frames
    expected=run(reference, sdk_context=reference is opend_market)
    result=run(opend_market)
    assert result[:3]==expected[:3],(result,expected)
    assert result[3]==[()] and len(expected[3])==5,(result[3],expected[3])
    assert len(result[1])==4 and result[0][2][0][1] is True and result[0][3][0][0]=='RuntimeError'
    assert result[0][0][0][0][0]['pre_price']==0.
    return len(result[0])


class QuoteWireTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo') and importlib.util.find_spec('pandas') and
                         opend_market.opend_snapshot_page,'official SDK parity runs in the production image')
    def test_watchlist_wire_against_official_sdk_and_dataframe(self):
        env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)}
        proc=subprocess.run([sys.executable,__file__,'sdk-fixture'],env=env,capture_output=True,text=True)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('6 quote states',proc.stdout)

    @unittest.skipUnless(opend_market.opend_snapshot_page,'requires the production quote decoder')
    def test_empty_response_defaults_and_truncated_wire(self):
        decode=opend_market.opend_snapshot_page
        self.assertEqual(decode(b'',lambda *_:None),(-1,'',None))
        self.assertEqual(decode(bytes.fromhex('0800'),lambda *_:None),(0,'',[]))
        with self.assertRaises(ValueError):
            decode(b'\x80',lambda *_:None)


if __name__=='__main__' and sys.argv[1:]==['sdk-fixture']:
    print(sdk_replay(), 'quote states matched the official SDK')
