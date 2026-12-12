"""Compare the public OpenD SDK calls and their side effects without connecting to a broker."""
import importlib
import os
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import opend_broker
from test_order_preview_parity import legacy


class Frame:
    def __init__(self,rows): self.rows=rows
    def to_dict(self,kind):
        assert kind=='records'
        return self.rows


class BrokerSdkAdapterParity(unittest.TestCase):
    def setUp(self):
        self.old=importlib.import_module(legacy().__package__+'.opend_broker')

    def test_query_and_order_argument_contract(self):
        order=dict(acc_id='18446744073709551614',env='SIMULATE',code='US.SPY',side='SELL',qty=2,
                   price=12.5,reference_price=12.25,order_type='NORMAL',time_in_force='DAY',session='RTH',
                   order_id='18446744073709551610',aux_price=3,trail_type='RATIO',trail_value=.5,trail_spread=1)
        def replay(module,reply):
            calls=[]
            class Context:
                def __getattr__(self,name):
                    if name.startswith('_'):raise AttributeError(name)
                    def call(*args,**kwargs):
                        calls.append((name,args,list(kwargs.items())))
                        if isinstance(reply,Exception):raise reply
                        return reply
                    return call
            broker=module.OpenDBroker()
            broker.ctx=Context()
            results=[]
            for name,args in [('accounts',()),('positions',(order['acc_id'],order['env'])),
                              ('funds',(order['acc_id'],order['env'])),('orders',(order['acc_id'],order['env'],False)),
                              ('capacity',(order,)),('capacity',(order,order['order_id'])),
                              ('unlock',(None,True)),('unlock',('fixture-value',False)),('place',(order,'fixture')),
                              ('modify',(order,True)),('modify',(order,False)),('quote',('BAD',)),('option_chain',('BAD',))]:
                try:result=getattr(broker,name)(*args)
                except Exception as error:result=type(error).__name__,str(error)
                results.append(result)
            return calls,results
        rows=[dict(acc_id=2**64-2,trd_env='SIMULATE',trdmarket_auth=['US']),
              dict(acc_id=2**64-3,trd_env='REAL',trdmarket_auth='US',sim_acc_type='FUTURES'),
              dict(acc_id=3,trd_env='OTHER',trdmarket_auth=['US']),dict(acc_id=4,trd_env='REAL',trdmarket_auth=[])]
        for reply in [(0,Frame(rows)),(0,Frame([])),(2,'响应错误'*250),RuntimeError('transport ended')]:
            with self.subTest(reply=type(reply)):
                self.assertEqual(replay(self.old,reply),replay(opend_broker,reply))

    def test_context_creation_reuse_close_and_rotation(self):
        def replay(module,rsa,fail):
            calls=[]
            class Ctx:
                def __init__(self,kind):self.kind=kind
                def get_sync_conn_id(self):return 333
                def close(self):calls.append(('close',self.kind))
            def construct(kind,**kwargs):
                calls.append((kind,dict(kwargs)))
                if fail and kind=='trade':raise RuntimeError('connect failed')
                return Ctx(kind)
            fake=SimpleNamespace(TrdMarket=SimpleNamespace(US='US'),
                SysConfig=SimpleNamespace(enable_proto_encrypt=lambda v:calls.append(('encrypt',v)),
                                          set_init_rsa_file=lambda v:calls.append(('rsa',v))),
                OpenSecTradeContext=lambda **k:construct('trade',**k),OpenQuoteContext=lambda **k:construct('quote',**k))
            with patch.dict(sys.modules,moomoo=fake),patch.dict(os.environ,{
                        'OPEND_RSA_FILE':rsa,'OPEND_PORT':'1234','OPEND_HOST':'fixture.invalid','TRADING_SECURITY_FIRM':'SIM'}):
                broker=module.OpenDBroker()
                try:
                    q=broker.ensure_quote()
                    self.assertIs(q,broker.ensure_quote())
                    t=broker.ensure()
                    self.assertIs(t,broker.ensure())
                    broker.close()
                    broker.ensure()
                    outcome=(broker.generation,broker.quote_ctx is None,broker.ctx.kind)
                except Exception as error:outcome=(broker.generation,type(error).__name__,str(error))
                return calls,outcome
        for rsa in ('','fixture-key-path'):
            for fail in (True,False):
                self.assertEqual(replay(self.old,rsa,fail),replay(opend_broker,rsa,fail))
