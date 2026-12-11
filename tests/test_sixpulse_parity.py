"""Compare all SixPulse indicator lines and alternating signals against V1, including numeric types."""
import importlib.util
import json
import os
from pathlib import Path
import random
import unittest
from app import sixpulse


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
