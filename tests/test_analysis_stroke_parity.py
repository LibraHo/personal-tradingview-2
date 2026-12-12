"""Preserve original wick coordinates, JSON number types and generated drawing identifiers."""
from importlib.util import module_from_spec, spec_from_file_location
import hashlib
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
    def test_consolidation_and_volume_bands_with_fractional_and_missing_volume(self):
        ref = None
        if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec = spec_from_file_location('app._reference_ranges',Path(root)/'app/analysis_drawings.py')
            ref = module_from_spec(spec)
            spec.loader.exec_module(ref)
        cases=list(fixtures())
        closes=[98,108]+[100.1+(i%3)*.04 for i in range(34)]
        for volumes in ([0], [1], [0.1, 0.3, 0.2], [None,0,100,100], [1000000000000.25, 0.001]):
            cases.append([[i+1,p,p+1,p-1,p,volumes[i%len(volumes)]] for i,p in enumerate(closes)])
        baseline=[[i,10,10,10,10,0] for i in range(32)]
        cases.extend([baseline, [[*r[:5],None] for r in baseline]])
        seen=set()
        for bars in cases:
            if ref:
                expected=ref.range_candidates(bars)
            else:
                with patch.object(drawings,'_native_ranges',None):
                    expected=drawings.range_candidates(bars)
            result=drawings.range_candidates(bars)
            self.assertEqual(json.dumps(result,sort_keys=True),json.dumps(expected,sort_keys=True))
            seen.update(r['id'] for r in result)
        self.assertEqual(seen,{'volume-band','consolidation'})

    def test_support_and_resistance_sides_evidence_and_ids(self):
        ref = None
        if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec = spec_from_file_location('app._reference_levels',Path(root)/'app/analysis_drawings.py')
            ref = module_from_spec(spec)
            spec.loader.exec_module(ref)
        seen = set()
        for bars in fixtures():
            for value in (0, 0.00001, 99.0, 102, bars[-1][4] if bars else 1):
                if ref:
                    expected = ref.level_candidates(bars,value)
                else:
                    with patch.object(drawings,'_native_levels',None):
                        expected = drawings.level_candidates(bars,value)
                actual = drawings.level_candidates(bars,value)
                self.assertEqual(json.dumps(actual,sort_keys=True),json.dumps(expected,sort_keys=True))
                seen.update(hit['id'] for hit in actual)
        self.assertEqual(seen, {'support','resistance'})

    def test_all_geometry_ids_wick_times_and_truncated_chain(self):
        ref = None
        if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec=spec_from_file_location('app._reference_strokes',Path(root)/'app/analysis_drawings.py')
            ref=module_from_spec(spec)
            spec.loader.exec_module(ref)
        digest = hashlib.sha256()
        hits = 0
        for bars in fixtures():
            def compare(service):
                pivots = service.pivots(bars)
                return (service.stroke_candidates(bars), pivots, service.swing_anchors(bars,pivots),
                        service.retracement(bars,pivots),service.pattern_proposals(bars))
            outcome=compare(drawings)
            encoded = json.dumps(outcome,sort_keys=True)
            if ref:
                self.assertEqual(encoded, json.dumps(compare(ref),sort_keys=True))
            digest.update(encoded.encode())
            actual=outcome[0]
            if actual:
                self.assertLessEqual(len(actual[0]['lines']),6)
                hits += 1
        self.assertGreater(hits,25)
        # Frozen V1 with its own pattern and drawing implementations, for source-only test runs.
        self.assertEqual(digest.hexdigest(), 'b0ea09e6ee028c598528c2221c9bd44448c3918dd8d423bfa86ffb96dc19e3f6')
