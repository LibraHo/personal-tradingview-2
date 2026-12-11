"""Replay account grants, cache expiry, rate limits and idle cleanup without OpenD."""
from contextlib import ExitStack
import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from app import trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


class BrokerAccessContracts(unittest.TestCase):
    def test_account_authorization_and_cache_boundaries(self):
        real, sim = '987654321987654321', '123456789123456789'
        def replay(module, root):
            class Broker(FakeBroker):
                def __init__(self):
                    super().__init__()
                    self.reads = []
                    self.reject_unlock = False
                    self.invalid_account = False
                def accounts(self):
                    self.reads.append('accounts')
                    return [{'acc_id':123,'trd_env':'SIMULATE'}] if self.invalid_account else super().accounts()
                def unlock(self, password=None, lock=False):
                    self.reads.append(('unlock',lock))
                    if self.reject_unlock:
                        raise RuntimeError('simulated SDK rejection')
                def quote(self, code):
                    self.reads.append(('quote',code))
                    return dict(code=code, price=len(self.reads))
                def option_chain(self, code, expiry=''):
                    self.reads.append(('chain',code,expiry))
                    return dict(contracts=[code,expiry])
                def close(self):
                    self.reads.append('close')
            broker = Broker()
            clock = [1000.]
            sleeps = []
            transcript = []
            with ExitStack() as stack:
                stack.enter_context(patch('time.time',side_effect=lambda:clock[0]))
                stack.enter_context(patch('time.monotonic',side_effect=lambda:clock[0]))
                stack.enter_context(patch('time.sleep',side_effect=lambda seconds:sleeps.append(seconds)))
                engine = module.TradeEngine(root,broker)
                engine.protection_tick = lambda:broker.reads.append('protection_tick')
                engine.pause_protections = lambda message:broker.reads.append(('pause',message))
                def event(name,*args):
                    broker.reads.clear()
                    sleeps.clear()
                    try:
                        result = getattr(engine,name)(*args)
                    except Exception as exc:
                        result = type(exc).__name__,str(exc)
                    transcript.append(copy.deepcopy((name, result, broker.reads, sleeps, engine.grant,
                                                      engine.previews, engine.account_cache, engine.last_activity)))
                event('account',sim,'SIMULATE')
                event('account',sim,'REAL')
                event('account',sim,'bad')
                event('authorize','owner',sim,'SIMULATE')
                event('authorize','owner',real,'REAL')
                for moment in (1015,1015.00001,1016):
                    clock[0]=moment
                    event('accounts')
                clock[0]+=16
                broker.invalid_account=True
                event('accounts')
                broker.invalid_account=False
                event('accounts')
                for code in ('a','a','b'):
                    event('quote',code)
                for delta in (3,.00001):
                    clock[0]+=delta
                    event('quote','a')
                for index in range(33):
                    event('option_chain','US.A',str(index))
                event('option_chain','US.A','31')
                for delta in (300,.00001):
                    clock[0]+=delta
                    event('option_chain','US.A','31')
                broker.reject_unlock=True
                event('unlock','owner',real,'fixture')
                broker.reject_unlock=False
                event('unlock','owner',real,'fixture')
                event('unlock','owner',real,'fixture')
                event('authorize','owner',real,'REAL')
                event('authorize','other',real,'REAL')
                event('state','other')
                event('state','owner')
                event('unlock','owner',real,'fixture')
                clock[0]+=60
                event('unlock','owner',real,'fixture')
                clock[0]+=.00001
                event('unlock','owner',real,'fixture')
                broker.generation+=1
                event('authorize','owner',real,'REAL')
                event('unlock','owner',real,'fixture')
                event('snapshot',real,'REAL')
                engine.previews.update(live={'expires':clock[0]+1},old={'expires':clock[0]})
                event('tick')
                clock[0]=engine.grant['expires']
                event('authorize','owner',real,'REAL')
                event('tick')
                event('lock')
                clock[0]+=120
                event('tick')
                clock[0]+=.00001
                event('tick')
                for _ in range(13):
                    event('rate')
                clock[0]+=30
                event('rate')
                return transcript
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            old = replay(legacy(),root/'prior')
            new = replay(trading,root/'current')
            self.assertEqual(len(old),len(new))
            for i,(actual,expected) in enumerate(zip(new,old)):
                with self.subTest(event=i):
                    self.assertEqual(actual,expected)
            self.assertTrue(any(isinstance(r[1],dict) and r[1].get('unlock') for r in new))
            self.assertTrue(any(r[2]==['protection_tick','close'] or 'close' in r[2] for r in new))
            self.assertEqual(new[-2][1],('TradeError','操作过于频繁，请稍后再试；已为券商限频预留余量'))

    def test_option_chain_and_whole_contract_sizing(self):
        from decimal import Decimal
        from itertools import product
        code='US.TEST991231C100000'
        stock='US.TEST'
        acc='123456789123456789'
        expiry='2099-12-31'
        quote=dict(stock_type='OPTION',last_price=2.5,option_valid=True,option_standard_type='STANDARD',
                   lot_size=100,option_contract_size=100,option_contract_multiplier=100,strike_time=expiry)
        row=dict(code=code,option_type='CALL',strike_price=100,option_standard_type='STANDARD')
        def replay(module, filename):
            engine = module.TradeEngine(filename,FakeBroker())
            trace=[]
            seen=[]
            def data(code):
                seen.append(('quote',code))
                return {'code':code,**(quote if code!=stock else {'stock_type':'STOCK','last_price':101})}
            engine.broker.quote=data
            def invoke(name,*args):
                seen.clear()
                engine.quote_cache.clear()
                engine.option_chain_cache.clear()
                try:
                    result=getattr(engine,name)(*args)
                except Exception as exc:
                    result=type(exc).__name__,str(exc)
                trace.append((result,seen.copy()))
            def read(name,result):
                def fn(*args):
                    seen.append(name)
                    return result
                return fn
            with patch('time.time',return_value=2000000000), patch.dict('os.environ',TRADING_OPTION_FEE_RESERVE_USD='5'):
                for strike,typ,standard in product((None,True,'100',100,102,-1,float('inf')),('CALL','PUT'),('STANDARD','ADJUSTED')):
                    rows=[dict(row,code='US.A',strike_price=strike,option_type=typ,option_standard_type=standard),
                          dict(row,code='US.B'),dict(row,code='US.C',strike_price=102)]
                    engine.broker.option_chain=read('chain',{'contracts':rows})
                    invoke('nearest_option',stock,expiry,'CALL')
                engine.broker.option_chain=read('chain',{'contracts':[]})
                for args in ((stock,expiry,'PUT'),('?',expiry,'CALL'),(stock,'','CALL'),(code,expiry,'CALL')):
                    invoke('nearest_option',*args)
                for fraction,funds,cap in product(('1','1/2','1/3','1/4','bad'),
                        ([],[{'cash':1001}],[{'usd_cash':'1000.99999999999999999','cash':99999}],
                         [{'usd_cash':0,'cash':99999}],[{'usd_cash':True}]),
                        (None,0,3.9,Decimal('3.99999999999999999999'),-1.1)):
                    engine.broker.funds=read('funds',funds)
                    engine.broker.capacity=read('capacity',{'max_cash_buy':cap})
                    invoke('option_size',acc,'SIMULATE',code,'BUY',fraction,2.5)
                for fraction,qty,available in product(('1/4','1/3','1/2','1'),(0,5,'20'),(0,1.2,5,20,True)):
                    positions=[dict(code=code,position_side='LONG',qty=qty,can_sell_qty=available)]
                    engine.broker.positions=read('positions',positions)
                    invoke('option_size',acc,'SIMULATE',code,'SELL',fraction,.99)
                for cap,fee in ((9999,'-2'),(1,'0'),(100,'1e-12'),(1000,'Infinity')):
                    engine.max_notional=cap
                    engine.broker.funds=read('funds',[{'cash':1000}])
                    engine.broker.capacity=read('capacity',{'max_cash_buy':10})
                    with patch.dict('os.environ',TRADING_OPTION_FEE_RESERVE_USD=fee):
                        invoke('option_size',acc,'SIMULATE',code,'BUY','1',.99)
            self.assertEqual(engine.broker.calls,[])
            return trace
        with tempfile.TemporaryDirectory() as folder:
            old=replay(legacy(),Path(folder)/'reference')
            new=replay(trading,Path(folder)/'current')
            self.assertEqual(len(old),221)
            for i,(a,b) in enumerate(zip(old,new)):
                with self.subTest(case=i):
                    self.assertEqual(a,b)
            self.assertTrue(any(isinstance(v,dict) and v.get('qty',0)>0 for v,_ in new))
