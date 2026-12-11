"""Preserve original wick coordinates, JSON number types and generated drawing identifiers."""
from importlib.util import module_from_spec, spec_from_file_location
import json
import math
import os
from pathlib import Path
import random
import unittest
from unittest.mock import patch

from app import analysis_drawings as drawings


def fixtures():
    yield []
    for n in (1, 2, 8, 41, 79, 159, 319, 639):
        for seed in range(8):
            rng = random.Random(repr((n, seed)))
            rows = []
            for i in range(n):
                base = 100 + 12*math.sin(i/(2+seed)) + rng.randint(-2,2)
                high, low = round(base+2,2), round(base-2,2)
                if seed%3==0:
                    high, low = int(high), int(low)
                if i and i%7==2:
                    high = rows[-1][2]
                    low = min(high,rows[-1][3]+1)
                elif i and i%7==5:
                    high,low = rows[-1][2]+1,rows[-1][3]-1
                rows.append([1_700_000_000+60*i,low,high,low,high,1000])
            yield rows
    # Guard the original unbounded integer ordering and type-sensitive JSON hashing.
    for offset in (10**40, 0):
        yield [[i+1,offset+h-1,offset+h,offset+h-2,offset+h,5]
               for i,h in enumerate([20,22,25,24,23,22,19,17,18,19,20,22,25,27,25]*4)]


class AnalysisStrokeParityTests(unittest.TestCase):
    def test_all_geometry_ids_wick_times_and_truncated_chain(self):
        ref = None
        if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec=spec_from_file_location('app._reference_strokes',Path(root)/'app/analysis_drawings.py')
            ref=module_from_spec(spec)
            spec.loader.exec_module(ref)
        eligible = hits = 0
        for bars in fixtures():
            if drawings._native_strokes is not None and drawings._native_strokes(bars) is not None:
                eligible += 1
            def compare(service):
                pivots = service.pivots(bars)
                return (service.stroke_candidates(bars), pivots, service.swing_anchors(bars,pivots),
                        service.retracement(bars,pivots),service.pattern_proposals(bars))
            if ref:
                expected=compare(ref)
            else:
                with patch.multiple(drawings,_native_strokes=None,_native_swing=None,_native_pivots=None):
                    expected=compare(drawings)
            outcome=compare(drawings)
            self.assertEqual(json.dumps(outcome,sort_keys=True),json.dumps(expected,sort_keys=True))
            actual=outcome[0]
            if actual:
                self.assertLessEqual(len(actual[0]['lines']),6)
                hits += 1
        self.assertGreater(hits,25)
        if drawings._native_strokes is not None:
            self.assertEqual(eligible,66)
