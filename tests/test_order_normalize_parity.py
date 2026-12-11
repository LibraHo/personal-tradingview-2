"""Compare the public order normalizer with V1 without placing any order."""
from contextlib import nullcontext
from datetime import datetime, timezone
from decimal import Decimal, localcontext
from itertools import product
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from app import trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


class OrderNormalization(unittest.TestCase):
    @unittest.skipUnless(trading._native_price, 'requires the Rust ticket number checks')
    def test_number_and_tick_precision_before_float_conversion(self):
        reference = legacy()
        cases = (None, True, False, [], {}, 0, 1e-25, -5, 'NaN', 'sNaN', 'Inf', '1e1000000',
                 100000000, 100000001, '100000000.000000000000000000001', ' １_０ ',
                 '.00001', '.00010', '.9999', '.99999', '1.0001', '1.0100', '1.0000000000000000001')
        def observe(fn, args):
            try:
                result = fn(*args)
                return type(result).__name__, str(result)
            except Exception as exc:
                return type(exc).__name__, str(exc)
        with localcontext() as ctx:
            for ctx.prec in (5, 28):
                for value in cases:
                    for name, args in [('number',(value,'测试',False)),('number',(value,'测试',True)),('price',(value,'测试'))]:
                        with patch.multiple(trading, _native_number=None, _native_price=None) if reference is trading else nullcontext():
                            expected = observe(getattr(reference,name), args)
                        self.assertEqual(observe(getattr(trading,name),args),expected,(value,name,ctx.prec))

    @unittest.skipUnless(trading._native_normalize, 'requires the Rust ticket normalizer')
    def test_order_terms_quotes_and_decimal_boundaries(self):
        reference = legacy()
        now = 1700000000
        stamp = datetime.fromtimestamp(now, timezone.utc).isoformat()
        stock = dict(acc_id='987654321987654321', env='REAL', code='us.sndk', side='BUY',
                     order_type='NORMAL', qty=1, price=8, aux_price=9, trail_value=5, trail_spread=.1)
        option = {**stock, 'code':'US.SNDK451230C100000'}
        metadata = dict(stock_type='OPTION', option_valid=True, option_standard_type='STANDARD',
                        option_contract_size=100, option_contract_multiplier=100, lot_size=100,
                        option_type='CALL', strike_time='2045-12-30', option_strike_price=100, stock_owner='US.SNDK')
        simulated = dict(acc_id='123456789123456789', env='SIMULATE')
        cases = []
        for kind, side, session, tif, sim, opt in product(sorted(trading.TYPES), ('BUY','SELL'),
                ('RTH','ETH','OVERNIGHT','ALL'), ('DAY','GTC'), (False,True), (False,True)):
            order = {**(option if opt else stock), **(simulated if sim else {}), 'order_type':kind,
                     'side':side, 'session':session, 'time_in_force':tif}
            cases.append((order, metadata if opt else {}))
        for key in ('qty','price','side','env','session','time_in_force','order_type','code','acc_id','close_position','protection'):
            for value in (None,True,[],{},'',0,-1,1.0001,'1.0000000000000000001','1e-310','NaN',' １_０ ','RTH'):
                cases.append(({**stock,key:value}, {}))
        for key in metadata.keys() | {'last_price','code','market_state'}:
            for value in (None,False,1,Decimal('99.9999999999999999999'),'bad',[]):
                cases.append((option, {**metadata,key:value}))
        for price in ('0.00001','.9999','1.001', '9.925','10000.01','2e7', True, 'Infinity', '1e-1000'):
            for kind in ('NORMAL','STOP_LIMIT','TRAILING_STOP_LIMIT'):
                for field in ('price','aux_price','trail_value','trail_spread'):
                    cases.append(({**stock, 'order_type':kind,'side':'SELL',field:price},{}))
        for mode in ('PRICE','PERCENTAGE','OTHER',[]):
            for value in (.001,.01,1.0001,1.00001,99.99,100,99.9999):
                cases.append(({**stock,'order_type':'TRAILING_STOP','side':'SELL','trail_type':mode,'trail_value':value},{}))
        for age in (-3,-2,0,5,6):
            cases.append(({**stock,'order_type':'MARKET'}, {'update_time':datetime.fromtimestamp(now-age,timezone.utc).isoformat()}))
        for base, quote in ((stock, {}),(option,metadata)):
            for tolerance, trigger, market in product((0,.013,.02), (None,7,8,100), ('AFTERNOON','CLOSED')):
                protection = dict(name='fixed',mode='STOP_LIMIT',percent=10,tolerance=tolerance,trigger_price=trigger)
                cases.append(({**base,'protection':protection},{**quote,'market_state':market}))
        def invoke(engine, data, quote):
            seen = []
            def read(code):
                seen.append(code)
                return {'code':code,'stock_type':'STOCK','last_price':100,'market_state':'AFTERNOON','update_time':stamp,**quote}
            engine.quote = read
            try:
                result = engine.normalize(data)
            except Exception as exc:
                result = type(exc).__name__,str(exc)
            return result,seen
        with tempfile.TemporaryDirectory() as directory, patch('time.time',return_value=now):
            old = reference.TradeEngine(Path(directory)/'old',FakeBroker())
            new = trading.TradeEngine(Path(directory)/'new',FakeBroker())
            accepted = 0
            errors = set()
            for data,quote in cases:
                with patch.multiple(trading,_native_normalize=None,_native_price=None,_native_number=None) if reference is trading else nullcontext():
                    previous = invoke(old,data,quote)
                actual = invoke(new,data,quote)
                self.assertEqual(actual,previous,(data,quote))
                if isinstance(actual[0],dict):
                    self.assertEqual([(k,type(v)) for k,v in actual[0].items()],
                                     [(k,type(v)) for k,v in previous[0].items()])
                    accepted += 1
                else:
                    errors.add(actual[0])
            self.assertGreater(accepted, 40)
            self.assertGreater(len(errors), 35)
            self.assertEqual(new.broker.calls, [])
