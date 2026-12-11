"""Frozen V1 arithmetic and input errors shared by scans and the chart indicator API."""
from collections import UserDict
from decimal import Decimal
import importlib
import math
import unittest
from unittest.mock import patch

from app import indicators
from test_order_preview_parity import legacy


def snapshot(call):
    def encode(x):
        if isinstance(x, dict):
            return tuple((k, encode(v)) for k, v in x.items())
        if isinstance(x, (list, tuple)):
            return tuple(encode(v) for v in x)
        return type(x).__name__, x.hex() if isinstance(x, float) else x
    try:
        return encode(call())
    except Exception as error:
        return type(error).__name__, str(error)


class BasicIndicatorParity(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.old = importlib.import_module(legacy().__package__ + '.indicators')

    def test_primary_lines_and_numeric_compatibility(self):
        cases = [('EMA',{}),('SMA',{'period':3}),('EMA',{'periods':[2,3,2]}),
                 ('BBI',{'periods':[1,3,5,3]}),('BBI',{'periods':[]}),('MACD',{'signal':2}),
                 ('RSI',{'period':3}),('VOLUME',{'period':2}),('BOLL',{'period':3,'stddev':'1.25'}),
                 ('DMI',{'period':2}),('ATR',{'period':2,'multiplier':'-1.5'}),('VWAP',{})]
        for prices in ([],[100.],[-0., 2., -1., 0., 4., 2.25],[2**63 + i for i in (3,-3,1,5)],
                       [1,2.5,3,1],[Decimal('2.25'),Decimal('1.50')],[None,1.,2.],
                       [1.5,float('inf'),2.5],[10**400,0,1]):
            bars = [dict(time=i,open=v,high=v,low=v,close=v,volume=2+i%3,session_date=['am','pm'][i%2],
                         trade_date=i//3) for i,v in enumerate(prices)]
            for name,params in cases:
                resets=('session','day','never') if name=='VWAP' else ('session',)
                for reset in resets:
                    with self.subTest(prices=prices,name=name,params=params,reset=reset):
                        self.assertEqual(snapshot(lambda:self.old.calculate(bars,name,params,reset)),
                                         snapshot(lambda:indicators.calculate(bars,name,params,reset)))

    def test_integer_volume_windows_keep_full_precision(self):
        samples = [0, 2**63-1, 2**63-1, None, -2**63, 2**53+1, -(2**53+3), 0, 0]
        for period in (1, 2, 3, 5, 9, 400):
            self.assertEqual(snapshot(lambda:self.old.sma(samples,period)),
                             snapshot(lambda:indicators.sma(samples,period)))

    def test_parameter_errors_and_input_contract(self):
        rows = [UserDict(open=1, high=2, low=0, close=1, volume=3, provider='fixture',
                         adjustment='qfq', fields={'aux':2})]
        for params in ([],False,{'period':None},{'period':10**90},{'period':True},{'periods':()},
                       {'periods':[True]},{'periods':[1,2,0]},{'periods':list(range(14))}):
            for name in ('SMA','BOLL','UNKNOWN'):
                self.assertEqual(snapshot(lambda:self.old.calculate(rows,name,params)),
                                 snapshot(lambda:indicators.calculate(rows,name,params)))
        for rule in ({'providers':['other']},{'providers':['fixture'],'adjustment':'none'},
                     {'fields':['aux','volume']},{'fields':['missing']},{'fields':['turnover']}):
            for value in (0,True,None,10**400,math.inf,Decimal('1.5')):
                rows[0]['turnover']=value
                with patch.dict(self.old.INPUTS,{'FIXTURE':rule}), patch.dict(indicators.INPUTS,{'FIXTURE':rule}):
                    self.assertEqual(snapshot(lambda:self.old.check_inputs(rows,'FIXTURE')),
                                     snapshot(lambda:indicators.check_inputs(rows,'FIXTURE')))
