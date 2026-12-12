import importlib.util
import math
import os
import random
import unittest
from pathlib import Path
from fractions import Fraction
from decimal import Decimal

from app import stock_watch_signals as live


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'),'native indicator wheel required')
class MacdEventsTests(unittest.TestCase):
    def test_waves_pivots_and_confirmation_bars_match_original(self):
        reference = self.archived()
        rng=random.Random(8129)
        for run in range(48):
            n=rng.randrange(20,260)
            bars=[{'close':rng.randrange(-200,200),'high':rng.randrange(5,104),'low':rng.randrange(-120,-4)} for _ in range(n)]
            dif=[rng.randrange(-10400,10400)*(10.**(run%13-8)) for _ in range(n)]
            hist=[rng.choice([0,1,1,-1,-1,2,-2]) for _ in range(n)]
            if run%3==0: dif[n//2]=None
            if run%4==0: bars[n//3]['close']=math.nan
            if run%5==0: hist=hist[:-7]
            if run%7==0: dif=dif[:-3]
            if run%9==0: bars[0]['low']=2**80
            for method,args in [('structure_lines',(bars,dif,hist)),('divergence_lines',(bars,dif))]:
                self.assertEqual(getattr(live,method)(*args),getattr(reference,method)(*args),(run,method))

    def archived(self):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen V1 indicator source')
        spec = importlib.util.spec_from_file_location('_v1_stock_watch_signals',Path(root)/'app/stock_watch_signals.py')
        reference = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(reference)
        return reference

    def test_original_numeric_types_errors_and_sequence_shapes(self):
        original = self.archived()
        def outcome(fn, *args):
            try:
                return fn(*args)
            except Exception as error:
                return type(error).__name__, str(error)
        for cast in [int,float,Fraction,Decimal]:
            for base in (0,2**53,2**80):
                pattern = [2,3,8,5,4,2,1,2,9,6,4,2,1,4,10,8,6,1]
                prices = [cast(base+p) for p in pattern]
                bars = [{'high':p,'low':-p,'close':p} for p in prices]
                dif = [cast(i) for i in [0,1,6,2,1,0,-1,0,5,2,1,0,-1,2,4,2,1,0]]
                hist = [(-1 if i%6<3 else 1) for i in range(len(dif))]
                for shape in (list,tuple):
                    for name, args in [('structure_lines',(bars,dif,hist)), ('divergence_lines',(bars,dif))]:
                        values = tuple(shape(v) for v in args)
                        self.assertEqual(outcome(getattr(live,name),*values),outcome(getattr(original,name),*values))
        for bad in (None,False,True,math.inf,math.nan,math.ulp(0.),'12',Decimal('0.25'),2**2048,10**306):
            self.assertEqual(outcome(live.two_digits,bad),outcome(original.two_digits,bad))
        for rows,d,h in [([{'close':None}],[object()],[1]),([{}],[0],[1]),([{'close':1}],[{}],[0])]:
            self.assertEqual(outcome(live.structure_lines,rows,d,h),outcome(original.structure_lines,rows,d,h))

    def test_rounding_failure_is_only_observed_on_valid_bars(self):
        with self.assertRaises(ZeroDivisionError):
            live.structure_lines([{'close':1}],[math.ulp(0.)],[1])
        self.assertTrue(all(v==[0] for v in live.structure_lines([{'close':1}],[math.ulp(0.)],[None]).values()))
