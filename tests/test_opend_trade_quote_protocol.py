"""Replay trading-ticket quote classification with no network or accounts."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock,patch

from app import opend_order_flow,opend_trade_quote
from app.broker_provider import TradeError
from app.opend_broker import OpenDBroker


def replay():
    log=ModuleType('moomoo.common.ft_logger')
    log.logger=log.FTLog=Mock()
    sys.modules[log.__name__]=log
    from moomoo import OpenQuoteContext
    from moomoo.common import utils
    from moomoo.common.constant import ProtoId, SecurityType
    from moomoo.common.pb import (Qot_GetSecuritySnapshot_pb2 as snapshots,Qot_GetStaticInfo_pb2 as basic,
                                  Qot_GetMarketState_pb2 as states)
    reference=OpenDBroker
    if root:=os.getenv('NAS_MARKET_V1_REFERENCE'):
        spec=importlib.util.spec_from_file_location('app._ticket_quote_reference',Path(root)/'app/opend_broker.py')
        mod=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        reference=mod.OpenDBroker

    class Context:
        get_market_snapshot=OpenQuoteContext.get_market_snapshot
        get_stock_basicinfo=OpenQuoteContext.get_stock_basicinfo
        get_market_state=OpenQuoteContext.get_market_state
        def get_security_firm(self): return self._OpenQuoteContext__security_firm
        def get_sync_conn_id(self): return 22
        def _get_sync_query_processor(self,pack,unpack):
            def call(**kwargs):
                status,detail,frame,proto,serial=pack(**kwargs)
                self.frames.append((proto,serial,frame))
                return (status,detail,None) if status else unpack(self.pages[proto])
            return call

    state=states.Response(retType=0)
    state.s2c.marketInfoList.add(name='样本',marketState=5).security.code='SPY'
    opt_code='SPY261016C500000'
    def page(kind,variant):
        snap=snapshots.Response(retType=0)
        q=snap.s2c.snapshotList.add()
        q.basic.security.market=11
        q.basic.security.code=opt_code if kind==8 else 'SPY'
        q.basic.type=kind
        q.basic.curPrice,q.basic.lotSize,q.basic.updateTime=3.5,100,'now'
        if variant!=0:
            q.basic.bidPrice,q.basic.askPrice,q.basic.name=float('nan'),-0.,'示例'
        if kind==8:
            q.optionExData.owner.market=11 if variant!=2 else 1
            q.optionExData.owner.code='SPY'
            q.optionExData.strikeTime='2026-10-16'
            q.optionExData.strikePrice=500
            q.optionExData.contractSizeFloat=100.
            if variant:
                q.optionExData.type=1
                q.optionExData.contractMultiplier=3.5
        return snap

    def run(native,symbol,quote,kind,market,firm):
        ctx=Context()
        ctx._OpenQuoteContext__security_firm=firm
        ctx.frames=[]
        ctx.pages={ProtoId.Qot_GetSecuritySnapshot:quote,ProtoId.Qot_GetStaticInfo:kind,ProtoId.Qot_GetMarketState:market}
        broker=(OpenDBroker if native else reference)()
        broker.quote_ctx=ctx
        chain=[]
        def option_chain(owner,expiry):
            chain.append((owner,expiry))
            return {'contracts':[{'code':'US.'+opt_code,'option_standard_type':'STANDARD'}]}
        broker.option_chain=option_chain
        views=[]
        with (patch.object(opend_trade_quote,'opend_ticket_quotes',wraps=opend_trade_quote.opend_ticket_quotes) as decoder,
              patch.object(opend_order_flow,'_native_request',opend_order_flow._native_request if native else None)):
            for _ in range(2):
                try:
                    value=broker.quote(symbol)
                except TradeError as e:
                    value=(type(e).__name__,str(e))
                views.append((value,dict(broker.security_types),list(chain)))
            if native and quote.retType==0 and symbol.startswith('US.'):
                assert decoder.call_count==2
        return json.dumps(views,ensure_ascii=False,allow_nan=False),ctx.frames

    count=0
    for wire in (utils.ProtoFMT.Json,utils.ProtoFMT.Protobuf):
        for encrypted in (False,True):
            with (patch.object(utils,'get_unique_id32',return_value=58),patch.object(utils.SysConfig,'get_proto_fmt',return_value=wire),
                  patch.object(utils.FutuConnMng,'is_conn_encrypt',return_value=encrypted),
                  patch.object(utils.FutuConnMng,'encrypt_conn_data',side_effect=lambda _,b:(0,'',b[::-1]))):
                for firm in ('FUTUINC','N/A'):
                    for static_kind in ('STOCK','ETF','IDX',None,'error'):
                        kind=basic.Response(retType=-1 if static_kind=='error' else 0,retMsg='static diagnostic')
                        if static_kind not in (None,'error'):
                            kind.s2c.staticInfoList.add().basic.secType=SecurityType.to_number(static_kind)[1]
                        for symbol,snap,session in [
                                ('US.SPY',page(3,0),state),('US.SPY',page(3,1),states.Response(retType=0)),
                                ('US.SPY',page(3,1),states.Response(retType=-1,retMsg='market diagnostic')),
                                ('US.SPY',snapshots.Response(retType=-1,retMsg='quote diagnostic'),state),
                                ('US.SPY',snapshots.Response(retType=0),state),('INVALID',page(3,1),state),
                                *(('US.'+opt_code,page(8,i),state) for i in range(3))]:
                            a,b=(run(native,symbol,snap,kind,session,firm) for native in (False,True))
                            assert a==b,(wire,encrypted,static_kind,symbol,a[0],b[0],a[1]==b[1])
                            count+=2
    return count


class TradingQuoteProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'),'requires pinned SDK')
    def test_trading_quote_uses_native_wire_and_preserves_public_fields(self):
        proc=subprocess.run([sys.executable,__file__,'replay'],env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)},capture_output=True,text=True)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('720 ticket quotes',proc.stdout)


if __name__=='__main__' and 'replay' in sys.argv:
    print(replay(),'ticket quotes')
