"""Offline replay of 3103 history through the public OpenD market adapter and pinned SDK."""
import contextlib
from datetime import date, datetime, timedelta
import importlib.util
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_history, opend_market


def replay(benchmark=False):
    log=ModuleType('moomoo.common.ft_logger')
    log.logger,log.FTLog=Mock(),Mock()
    sys.modules[log.__name__]=log
    from moomoo import OpenQuoteContext,SecurityFirm
    from moomoo.common import utils
    from moomoo.common.pb import Qot_RequestHistoryKL_pb2 as pb

    prior=opend_market
    if root:=os.getenv('NAS_MARKET_V1_REFERENCE'):
        spec=importlib.util.spec_from_file_location('app._history_reference',Path(root)/'app/opend_market.py')
        prior=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(prior)

    def response(rows,key=None):
        reply=pb.Response(retType=0)
        reply.s2c.security.market=11;reply.s2c.security.code='BRK.B'
        for item in rows:
            row=reply.s2c.klList.add()
            for name,value in item.items():setattr(row,name,value)
        if key is not None:reply.s2c.nextReqKey=key
        return reply

    start=datetime(2026,11,25,9,30)
    def bar(i):
        return dict(time=(start+timedelta(minutes=i)).strftime('%Y-%m-%d %H:%M:%S'),isBlank=False,
                    openPrice=12+i*.25,closePrice=14.15+i*.15,highPrice=20+i*.25,lowPrice=7+i*.11,
                    hpVolume=.5+i,volume=2**54+i,turnover=125*i,timestamp=3.5)

    sample=bar(0)
    initial=response([sample,dict(time='invalid blank',isBlank=True,openPrice=999),
                      dict(time='2026-11-25 09:32:00',closePrice=15,isBlank=False),
                      dict(time='2026-11-25 09:33:00',volume=33,isBlank=False,turnover=-1)])
    big=response([bar(i) for i in range(1000)],b'\x00\xffA')
    spare=response([bar(1000)])
    partial=response([bar(i) for i in range(3)],b'')
    error=pb.Response(retType=-99,retMsg='fixture permission denied')
    end=date(2026,12,1)
    def run(module,use_native,key,adjustment,pages):
        class Context:
            _OpenQuoteContext__security_firm=SecurityFirm.NONE
            def get_security_firm(self):return self._OpenQuoteContext__security_firm
            def get_sync_conn_id(self):return 15
            def close(self):pass
            request_history_kline=OpenQuoteContext.request_history_kline
            def _get_sync_query_processor(self,pack,unpack):
                assert (pack is opend_history._pack)==use_native
                def query(**kwargs):
                    ret,msg,frame,proto,serial=pack(**kwargs)
                    requests.append((ret,msg,frame,proto,serial))
                    if ret:return ret,msg,None
                    raw=pages[len(requests)-1]
                    if raw is None:
                        return -1,'PacketErr.Timeout',None
                    return unpack(raw)
                return query
        with contextlib.ExitStack() as stack:
            if not use_native:stack.enter_context(patch.object(opend_history,'_native_page',None))
            stack.enter_context(patch.object(utils,'get_unique_id32',return_value=41))
            stack.enter_context(patch('time.time',return_value=1000))
            bridge=module.OpenDMarket(None,{})
            bridge.ctx=Context()
            delays=[];requests=[]
            bridge.rate_limit=lambda:delays.append(len(requests))
            try:
                result=bridge.fetch_bars(key,8,end,adjustment)
            except Exception as exc:
                result=(type(exc).__name__,str(exc))
            return result,requests,delays,bridge.last_error,bridge.permission_errors
    cases=[]
    for symbol in ('US.BRK.B','SH.600000','SZ.000001'):
        for period in ('5m','60m','120m','240m','1d','1w','1mo'):
            for adjustment in ('none','qfq','hfq'):
                cases.append(((symbol,period,'all'),adjustment,[initial]))
    for symbol in ('US.SNDK','SH.600000'):
        for stamp in ('2026-11-01 01:30:00','2026-03-08 02:30:00','1991-04-14 02:15:00',
                      '1970-01-01 00:00:00','2026-1-2 9:3:7','0000-01-01 00:00:00',
                      '2026-02-30 14:00:00','2026-12-01 10:00:60',' 2026-12-01 10:00:00'):
            cases.append(((symbol,'1m','regular'),'qfq',[response([{**sample,'time':stamp}])]))
    for p in ([big,spare],[partial,spare],[partial,error],[response([],b'abc'),initial],[error],
              [pb.Response(retType=0)],[pb.Response()],[response([dict(time=sample['time'],volume=1)])],
              [response([{**sample,'highPrice':float('inf')}])],[response([{**sample,'hpVolume':float('nan')}])],
              [response([dict(time='invalid')],b'next'),error]):
        cases.append((('US.AAPL','15m','extended'),'qfq',p))
    for key,adj,pages in cases:
        expected=run(prior,False,key,adj,pages)
        actual=run(opend_market,True,key,adj,pages)
        assert actual==expected,(key,adj,actual[0] if len(str(actual[0]))<400 else str(actual[0])[:400],
                                 str(expected[0])[:400],actual[2:],expected[2:],actual[1]==expected[1])
    # Positive controls exclude a common setup failure from the parity count.
    one=run(opend_market,True,('US.BRK.B','5m','all'),'qfq',[initial])[0]
    assert len(one)==3 and one[0]['volume']==.5 and one[1]['open']==one[0]['open'] and one[-1]['turnover'] is None,one
    many=run(opend_market,True,('US.AAPL','15m','extended'),'qfq',[big,spare])
    assert len(many[0])==1001 and many[2]==[0,1] and len(many[1])==2,many[2:]
    assert run(opend_market,True,('US.AAPL','15m','extended'),'qfq',[partial,spare])[2]==[0]
    key=('US.AAPL','15m','extended')
    recovered=run(opend_market,True,key,'qfq',[big,None,spare])
    assert recovered[0]==many[0] and recovered[2]==[0,1,2]
    assert recovered[1][1]==recovered[1][2] and recovered[3]==many[3]
    failed=run(opend_market,True,key,'qfq',[None,big,None])
    assert failed[2]==[0,1,2] and '重试后仍未返回' in failed[0][1],failed[0]
    assert run(opend_market,True,key,'qfq',[error])[2]==[0]
    if benchmark:
        old=[];new=[]
        for i in range(12):
            for native,samples,module in ([(False,old,prior),(True,new,opend_market)] if i%2==0 else [(True,new,opend_market),(False,old,prior)]):
                t=time.perf_counter();run(module,native,('US.AAPL','15m','extended'),'qfq',[big,spare])
                samples.append(1000*(time.perf_counter()-t))
        print('1001 bars median ms',statistics.median(old),statistics.median(new))
    return len(cases)


class HistoryProtocolTests(unittest.TestCase):
    @unittest.skipUnless(opend_history._native_page, 'requires Rust decoder')
    def test_empty_and_truncated_wire_responses(self):
        status, detail, page = opend_history._native_page(bytes((8, 0)))
        self.assertEqual((status, detail, len(page), page.next_key), (0, '', 0, None))
        self.assertEqual(page.bars(True, opend_history._parse_time), [])
        self.assertEqual(opend_history._native_page(b''), (-1, '', None))
        with self.assertRaises(ValueError):
            opend_history._native_page(bytes((8,)))


    @unittest.skipUnless(importlib.util.find_spec('moomoo') and opend_history._native_page,'requires official SDK and Rust decoder')
    def test_history_pages_against_sdk(self):
        env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)}
        proc=subprocess.run([sys.executable,__file__,'replay'],env=env,capture_output=True,text=True)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('92 history replays',proc.stdout)

if __name__=='__main__' and 'replay' in sys.argv:
    print(replay('bench' in sys.argv),'history replays')
