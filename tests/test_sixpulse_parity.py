"""Compare all SixPulse indicator lines and alternating signals against V1, including numeric types."""
import importlib.util
import json
import os
from pathlib import Path
import random
import unittest
from app import plan_follow, sixpulse


class SixPulseParity(unittest.TestCase):
    def test_votes_diagnostics_and_alternating_signals(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen V1 SixPulse')
        spec=importlib.util.spec_from_file_location('app._reference_sixpulse', Path(root)/'app/sixpulse.py')
        old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(old)
        rng=random.Random(430)
        history=[dict(close=10+rng.random(), high=12+rng.random(), low=8+rng.random()) for _ in range(220)]
        inputs=[[], history[:1], history[:13], history, [dict(close=7, high=7, low=7)]*26,
                [dict(close=i%11, high=15, low=0) for i in range(90)],
                [dict(close=2**58+i, high=2**58+i+4, low=2**58+i-7) for i in range(37)],
                [dict(close=1.0+(-1)**i*1e-15, high=1.+2e-15, low=1.-2e-15) for i in range(65)]]
        for bars in inputs:
            for overrides in ({}, {key:1 for key in old.DEFAULTS}, dict(signal=2, bbi1=2000),
                              dict(fast=5,slow=28,rsiFast=2,mtmSlow=22,lwrPeriod=6)):
                params=dict(old.DEFAULTS, **overrides)
                expected=old.calculate_sixpulse(bars, params)
                actual=sixpulse.calculate_sixpulse(bars, params)
                self.assertEqual(json.dumps(actual),json.dumps(expected), (len(bars),overrides))
                for config in ({},dict(confirm='live',enabled=['RSI']),dict(enabled=['MTM','BBI','MACD'],enterReds=2,exitGreens=2)):
                    self.assertEqual(json.dumps(sixpulse.signal_values(actual,config)),
                                     json.dumps(old.signal_values(expected,config)), (len(bars),overrides,config))


    def test_plan_boundary_matches_original_at_valid_cents(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen V1 trading plan functions')
        spec=importlib.util.spec_from_file_location('app._reference_follow',Path(root)/'app/plan_follow.py')
        old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(old)
        baseline=importlib.util.spec_from_file_location('app._pure_six',Path(root)/'app/sixpulse.py')
        pure=importlib.util.module_from_spec(baseline)
        baseline.loader.exec_module(pure)
        old.compute_six=pure.calculate_sixpulse
        rng=random.Random(823)
        for size in (1,2,9,24,57):
            for base in (.007,22,90,2**54):
                rows=[dict(close=base*(1+rng.uniform(-.04,.04)), high=base*1.08,low=base*.93) for _ in range(size)]
                for params in ({}, dict(bbi1=1,bbi2=2,bbi3=3,bbi4=4,kdjPeriod=2,lwrPeriod=2)):
                    for signal,threshold in [('reds',6),('greens',3),('reds',2)]:
                        c=dict(params=params,signal=signal,threshold=threshold)
                        self.assertEqual(plan_follow.six_boundary(rows,c),old.six_boundary(rows,c),
                                         (size,base,params,signal,threshold))

    def test_nonvector_series_and_vote_errors(self):
        from collections import UserDict
        from decimal import Decimal
        from fractions import Fraction
        from nasmarket_scan_native import sixpulse_scalar
        from test_order_preview_parity import legacy
        import importlib
        old=importlib.import_module(legacy().__package__+'.sixpulse')
        def capture(fn,*args):
            try:return repr(fn(*args))
            except Exception as e:return type(e).__name__,str(e)
        params=dict(old.DEFAULTS, bbi1=2,bbi2=2,bbi3=2,bbi4=2,kdjPeriod=2,lwrPeriod=2)
        for line in ([2**63,2**63+1,-2**63,7]*3,[Decimal('2.1'),Decimal('3.4'),Decimal('1.0')]*4,
                     [Fraction(2,7),Fraction(3,4),Fraction(-4,7)]*4,
                     [float('nan'),float('inf'),-0.,8.,-3.,0.]*2,[True,False,2,3]*3):
            rows=[dict(high=x+1,low=x-1,close=x) for x in line]
            for make in (lambda:rows,lambda:tuple(rows),lambda:iter(rows),lambda:[UserDict(r) for r in rows],lambda:rows+[{}]):
                # Exercise both the production dispatcher and the scalar kernel
                # directly, including single-use iterators.
                expected = capture(old.calculate_sixpulse, make(), params)
                self.assertEqual(expected, capture(sixpulse.calculate_sixpulse, make(), params))
                self.assertEqual(expected, capture(sixpulse_scalar, make(), params))
            for n in (0,2,4,Fraction(2,3)):
                for exp in (False,True):
                    self.assertEqual(capture(old.smooth,line,n,exp),capture(sixpulse.smooth,line,n,exp))
            for v in (1,100,Fraction(1,3),None):
                self.assertEqual(capture(old.ratio,line,line[1:],v),capture(sixpulse.ratio,line,line[1:],v))
        for config in ({},{'enabled':[]},{'enabled':['KDJ','KDJ']},{'enterReds':'2'},
                       {'enabled':['MACD','RSI'],'enterReds':1,'exitGreens':1},{'confirm':'live'},
                       {'enabled':['KDJ'],'confirm':'live'}):
            self.assertEqual(capture(old.signal_settings,config),capture(sixpulse.signal_settings,config))
            for line in ([0,1,None,0,1],[],[Decimal(1),True,'2',0],[Fraction(1,2),2**60,0]):
                votes={name:list(line) for name in old.ROWS}
                for v in (votes, {'MACD':line}, {**votes,'RSI':[]},UserDict(votes)):
                    self.assertEqual(capture(old.signal_values,v,config),capture(sixpulse.signal_values,v,config))
