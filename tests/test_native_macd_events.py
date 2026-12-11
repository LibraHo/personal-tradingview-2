import importlib.util
import math
import os
import random
import unittest
from pathlib import Path
from unittest.mock import patch

from app import stock_watch_signals as live


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'),'native indicator wheel required')
class MacdEventsTests(unittest.TestCase):
    def test_waves_pivots_and_confirmation_bars_match_original(self):
        from nasmarket_scan_native import macd_wave_events
        reference=live
        if source:=os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec=importlib.util.spec_from_file_location('_v1_stock_watch_signals',Path(source)/'app/stock_watch_signals.py')
            reference=importlib.util.module_from_spec(spec)
            spec.loader.exec_module(reference)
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
                with patch.object(live,'_native_events',None):
                    expected=getattr(reference,method)(*args)
                with patch.object(live,'_native_events',wraps=macd_wave_events) as routed:
                    self.assertEqual(getattr(live,method)(*args),expected,(run,method))
                    routed.assert_called_once()

    def test_rounding_failure_is_only_observed_on_valid_bars(self):
        from nasmarket_scan_native import macd_wave_events
        with patch.object(live,'_native_events',macd_wave_events):
            with self.assertRaises(ZeroDivisionError):
                live.structure_lines([{'close':1}],[math.ulp(0.)],[1])
            self.assertTrue(all(v==[0] for v in live.structure_lines([{'close':1}],[math.ulp(0.)],[None]).values()))
