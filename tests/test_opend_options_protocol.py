"""Public option-chain replies, cache boundaries and wire frames against the pinned OpenD SDK."""
from datetime import date, timedelta
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_options
from app.broker_provider import BrokerRejected, TradeError
from app.opend_broker import OpenDBroker


def replay():
    log=ModuleType('moomoo.common.ft_logger')
    log.logger,log.FTLog=Mock(),Mock()
    sys.modules[log.__name__]=log
    from moomoo import OpenQuoteContext
    from moomoo.common import utils
    from moomoo.common.pb import Qot_GetOptionChain_pb2 as chains,Qot_GetOptionExpirationDate_pb2 as dates
    from moomoo.common.constant import ProtoId
    root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    reference=OpenDBroker
    if root:
        spec=importlib.util.spec_from_file_location('app._option_reference',Path(root)/'app/opend_broker.py')
        mod=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        reference=mod.OpenDBroker

    expiry=dates.Response(retType=0)
    for value in ('2026-11-10','','2026-10-05',None,'2026-10-05'):
        row=expiry.s2c.dateList.add()
        if value is not None:
            row.strikeTime=value
    contracts=chains.Response(retType=0)
    for group in range(2):
        pair=contracts.s2c.optionChain.add()
        for i in range(8):
            legs=pair.option.add()
            for j,leg in enumerate((legs.call,legs.put)):
                leg.basic.security.code=f'SPY{group}{i}{j}'
                leg.basic.security.market=11 if i else 500
                leg.basic.id=2**62+i
                leg.basic.lotSize=100
                leg.basic.name='合约'
                if i==7:
                    continue
                leg.basic.secType=i
                data=leg.optionExData
                data.owner.market,data.owner.code=11,'SPY'
                data.strikeTime='2026-10-05' if i%2 else ''
                data.strikePrice=[-0.,51.5,50.,float('nan'),float('inf'),-3.,50.][i]
                data.type=i
                data.suspend=bool(i%2)
                data.indexOptionType=i
                if i%2:
                    data.expirationCycle=data.optionStandardType=data.optionSettlementMode=i
    class Context:
        get_option_expiration_date=OpenQuoteContext.get_option_expiration_date
        get_option_chain=OpenQuoteContext.get_option_chain
        def get_sync_conn_id(self): return 321
        def get_security_firm(self): return self._OpenQuoteContext__security_firm
        def _get_sync_query_processor(self, pack, unpack):
            def send(**kwargs):
                status,detail,body,proto,serial=pack(**kwargs)
                self.frames.append((proto,serial,body))
                if status: return status,detail,None
                return unpack(self.reply[proto])
            return send
    def trace(native,firm,expiry_page,chain_page):
        ctx=Context()
        ctx._OpenQuoteContext__security_firm=firm
        ctx.reply={ProtoId.Qot_GetOptionExpirationDate:expiry_page,ProtoId.Qot_GetOptionChain:chain_page}
        ctx.frames=[]
        broker=(OpenDBroker if native else reference)()
        broker.quote_ctx=ctx
        observations=[]
        base=1000.
        original=opend_options.opend_options_request
        with patch.object(opend_options,'opend_options_request',wraps=original) as encode:
            if reference is OpenDBroker and not native:
                from app import opend_order_flow
                guard=patch.object(opend_order_flow,'_native_request',None)
            else:
                from contextlib import nullcontext
                guard=nullcontext()
            with guard:
                days=['','bad-date','2026-1-2','2026-1-2','2026-1-2',None]
                days += [str(date(2026,1,5)+timedelta(days=i)) for i in range(33)]
                days += ['2026-1-2','2026-01-06']
                for i,day in enumerate(days):
                    now=base+(302 if i==3 else 302.0001 if i==4 else i if i<=2 else 302+i)
                    with patch('time.time',return_value=now):
                        try:
                            result=broker.option_chain('US.SPY',day)
                        except (BrokerRejected,TradeError) as error:
                            result=('error',str(error))
                    observations.append((result,len(ctx.frames),list(broker.option_metadata)))
            if native: assert encode.call_count==len(ctx.frames)
        return observations,ctx.frames,broker.option_metadata
    count=0
    for fmt in (utils.ProtoFMT.Json,utils.ProtoFMT.Protobuf):
        for encrypted in (False,True):
            with (patch.object(utils,'get_unique_id32',return_value=77),patch.object(utils.SysConfig,'get_proto_fmt',return_value=fmt),
                  patch.object(utils.FutuConnMng,'is_conn_encrypt',return_value=encrypted),
                  patch.object(utils.FutuConnMng,'encrypt_conn_data',side_effect=lambda _,b:(0,'',b[::-1]))):
                for firm in ('FUTUINC','N/A','unknown'):
                    for e,c in ((expiry,contracts),(dates.Response(retType=0),chains.Response(retType=0)),
                                (dates.Response(retType=-2,retMsg='date issue'),chains.Response(retType=-1,retMsg='chain issue'))):
                        a,b=(trace(native,firm,e,c) for native in (False,True))
                        assert a[1]==b[1],(fmt,encrypted,firm,'request frames')
                        assert a[0]==b[0],(fmt,encrypted,firm,next((i,left,right) for i,(left,right) in enumerate(zip(a[0],b[0])) if left!=right))
                        assert a[2]==b[2],(fmt,encrypted,firm,'cached fields')
                        count+=len(a[0])
    return count


class OptionProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'),'requires pinned SDK')
    def test_offline_contracts_and_expirations(self):
        proc=subprocess.run([sys.executable,__file__,'replay'],env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)},
                            capture_output=True,text=True)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('1476 option queries',proc.stdout)


if __name__=='__main__' and 'replay' in sys.argv:
    print(replay(),'option queries')
