"""Replay chart analysis sampling without a market-data or agent connection."""
import importlib
import unittest
from types import SimpleNamespace
from unittest.mock import patch
from fastapi import HTTPException

from app import market_analysis
from test_order_preview_parity import legacy


class AnalysisSampleParity(unittest.TestCase):
    def test_market_modes_periods_paging_and_errors(self):
        original = importlib.import_module(legacy().__package__ + '.market_analysis')
        hits = []
        bars = [dict(time=i,open=1+i,high=3+i,low=0,close=2.5,volume=None if i%3==1 else 50,
                     session=('regular','pre','overnight','post')[i%4]) for i in range(26)]
        bars[9]['close'] = float('nan')
        bars[10]['volume'] = 'missing'

        def replay(module, chart, period, limit, before, payload):
            hits.clear()
            def read(params):
                hits.append(dict(params))
                if isinstance(payload, Exception):
                    raise payload
                return payload
            with patch.object(module,'read_analysis_bars',read):
                try:
                    result = module.sample(chart,period,limit,before)
                except Exception as error:
                    result = (type(error).__name__, str(error))
            return result,hits[:]

        for symbol in ('US.SPY','SH.600000'):
            for period in original.PERIODS:
                for mode in ('regular','extended','all'):
                    for names in ([],['SMA','SMA','RSI'],['CHIEF_RESONANCE_PANE']):
                        chart = SimpleNamespace(symbol=symbol, period=period, mode=mode, indicators=names, adjustment='qfq')
                        self.assertEqual(original.reference_periods(chart),market_analysis.reference_periods(chart))
                        for limit,before in [(18,None),(7,100),(0,100)]:
                            data = {'bars':bars,'has_more':False,'adjustment':'none','next_before':19,
                                    'series_revision':'test','stale':'fixture','provider':'replay'}
                            args = chart,period,limit,before,data
                            with self.subTest(symbol=symbol,period=period,mode=mode,names=names,limit=limit):
                                self.assertEqual(replay(original,*args),replay(market_analysis,*args))
        chart = SimpleNamespace(symbol='US.TEST',period='5m',mode='regular',adjustment=None)
        for data in [OSError('read'), HTTPException(403,'denied'), {}, {'bars':[]}, {'bars':[],'has_more':True},
                     {'bars':[bars[0],{}]}, {'bars':[dict(bars[0],time=2**1100)]}, {'bars':None}]:
            args = chart,'5m',40,None,data
            self.assertEqual(replay(original,*args),replay(market_analysis,*args))
