"""Compare preview contents, broker reads and capacity errors with a simulated broker."""
import contextlib
import importlib
import sys
import os
import tempfile
import unittest
from decimal import Decimal
from pathlib import Path
from types import ModuleType
from unittest.mock import Mock, patch
from app import trading
from test_trading import FakeBroker


def legacy():
    if not (root := os.getenv('NAS_MARKET_V1_REFERENCE')):
        return trading
    package = ModuleType('_v1_preview_reference')
    package.__path__ = [str(Path(root)/'app')]
    sys.modules[package.__name__] = package
    return importlib.import_module(package.__name__+'.trading')


@unittest.skipUnless(trading._native_preview and trading._native_capacity,'requires Rust order previews')
class OrderPreviewParity(unittest.TestCase):
    def test_place_modify_cancel_and_capacity(self):
        acc = '123456789123456789'
        base = dict(acc_id=acc, env='SIMULATE', code='US.SNDK', qty=10, price=100,
                    order_type='NORMAL', side='BUY', session='RTH', time_in_force='DAY')
        existing = dict(order_id='987654321012345678',code='US.SNDK',qty=10,dealt_qty=2.5,
                        trd_side='SELL',price=96,order_type='NORMAL',order_status='FILLED_PART',session='RTH')
        def replay(module, db, use_native):
            broker = FakeBroker()
            engine = module.TradeEngine(db,broker)
            reads = Mock()
            for name in ('accounts','capacity','positions','orders','quote','place','modify'):
                fn = Mock(wraps=getattr(broker,name))
                reads.attach_mock(fn, name)
                setattr(broker,name,fn)
            observed = []
            with contextlib.ExitStack() as stack:
                if not use_native:
                    stack.enter_context(patch.multiple(trading,_native_preview=None,_native_capacity=None))
                stack.enter_context(patch('time.time',return_value=1700000000))
                stack.enter_context(patch('secrets.token_urlsafe',return_value='fixture-preview'))
                def take(data, rows=None, cash=1000, available=100):
                    broker.rows = [] if rows is None else rows
                    broker.available, broker.cash_qty = available, cash
                    engine.account_cache = (0,[])
                    engine.quote_cache.clear()
                    engine.previews.clear()
                    reads.reset_mock()
                    try:
                        value = engine.preview('fixture-owner',data)
                    except Exception as error:
                        value = type(error).__name__,str(error)
                    self.assertFalse(broker.place.called or broker.modify.called)
                    observed.append((value,dict(engine.previews),list(reads.mock_calls)))
                for cash in (10,Decimal('9.999999999999999999'),None,True,-3):
                    take(base,cash=cash)
                for avail in (10,9,0,-.5,'bad',100):
                    take({**base,'side':'SELL'},available=avail)
                for qty, avail, orders in ((99,100,[]),(100,98,[]),(100,100,[]),
                        (100,100,[{**existing,'trd_side':'BUY'}]),(100,100,[{**existing,'order_status':'FILLED_ALL'}])):
                    take({**base,'qty':qty,'side':'SELL','close_position':True},orders,available=avail)
                for action in ('MODIFY','CANCEL'):
                    for row in (existing,{**existing,'order_type':'MARKET'},
                                {**existing,'order_status':'CANCELLED_ALL'},{**existing,'session':None},
                                {**existing,'dealt_qty':10},{**existing,'dealt_qty':'bad'}):
                        take({**base,'action':action,'order_id':existing['order_id']},[row])
                for action in ('HOLD',None,[]):
                    take({**base,'action':action})
            return observed
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            expected = replay(legacy(),path/'old.db',False)
            actual = replay(trading,path/'new.db',True)
            self.assertEqual(len(actual),31)
            for i,(got,prior) in enumerate(zip(actual,expected)):
                with self.subTest(scenario=i):
                    self.assertEqual(got,prior)
