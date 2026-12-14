"""Preserve original wick coordinates, JSON number types and generated drawing identifiers."""
from importlib.util import module_from_spec, spec_from_file_location
import hashlib
import json
import math
import os
from pathlib import Path
import random
import unittest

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
        digest=hashlib.sha256()
        seen=set()
        for bars in cases:
            result=drawings.range_candidates(bars)
            encoded=json.dumps(result,sort_keys=True)
            digest.update(encoded.encode())
            if ref:
                self.assertEqual(encoded,json.dumps(ref.range_candidates(bars),sort_keys=True))
            seen.update(r['id'] for r in result)
        self.assertEqual(digest.hexdigest(),'19e955eef556e9c2399150129a6e1990544e10665aacc92b5a9147dbaa92bcdd')
        self.assertEqual(seen,{'volume-band','consolidation'})

    def test_support_and_resistance_sides_evidence_and_ids(self):
        ref = None
        if root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec = spec_from_file_location('app._reference_levels',Path(root)/'app/analysis_drawings.py')
            ref = module_from_spec(spec)
            spec.loader.exec_module(ref)
        digest=hashlib.sha256()
        seen = set()
        for bars in fixtures():
            for value in (0, 0.00001, 99.0, 102, bars[-1][4] if bars else 1):
                actual=drawings.level_candidates(bars,value)
                encoded=json.dumps(actual,sort_keys=True)
                digest.update(encoded.encode())
                if ref:
                    self.assertEqual(encoded,json.dumps(ref.level_candidates(bars,value),sort_keys=True))
                seen.update(hit['id'] for hit in actual)
        self.assertEqual(digest.hexdigest(),'0628490775e5dce48365de70e6fa343302047151703a3a2f11d85df1b86829eb')
        self.assertEqual(seen, {'support','resistance'})

    def test_noncanonical_price_arithmetic_against_v1(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen V1 for exception comparisons')
        spec=spec_from_file_location('app._reference_price_edges',Path(root)/'app/analysis_drawings.py')
        old=module_from_spec(spec)
        spec.loader.exec_module(old)
        def outcome(fn,*args):
            try:
                return json.dumps(fn(*args),sort_keys=True)
            except Exception as error:
                return type(error).__name__,str(error)
        for base in (0,10**50):
            rows=[[i+1,base+102,base+105,base+97,base+101+(i%3),None if i%4 else 10**54+i] for i in range(23)]
            for col,value in ((1,base),(2,0),(3,0),(3,-1),(3,None),(4,base-1000),(4,base+1000),(5,-100)):
                bars=[r.copy() for r in rows]
                bars[5][col]=value
                for name,args in [('range_candidates',(bars,)),('level_candidates',(bars,base+100))]:
                    with self.subTest(base=base,col=col,value=value,name=name):
                        self.assertEqual(outcome(getattr(drawings,name),*args),outcome(getattr(old,name),*args))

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
            # Check V2 against the recent path, then reconstruct the V1
            # six-leg export on legacy anchors for the frozen digest.
            if outcome[0]:
                from app.structure import report_anchors
                lines = outcome[0][0]['lines']
                ends = [lines[0]['points'][0], *(line['points'][1] for line in lines)]
                if max(r[2] for r in bars) < 2**40:
                    self.assertEqual([(p['time'], p['price']) for p in ends],
                                     [(bars[i][0], bars[i][k]) for i,k in report_anchors(bars)])
                else:
                    for p in ends:
                        self.assertIn(p['price'], bars[p['time']-1][2:4])
                from chan_reference import _reference_anchors
                from nasmarket_scan_native import analysis_geometry
                def geometry(points):
                    ends = [dict(time=bars[i][0],price=bars[i][col]) for i,col in points]
                    return [analysis_geometry('trend',a,b) for a,b in zip(ends,ends[1:])]
                self.assertEqual(lines,geometry(_reference_anchors(bars,recent=True)))
                outcome[0][0]['lines'] = geometry(_reference_anchors(bars)[-7:])
            # The frozen digest covers the original eight templates and fields.
            legacy = {'W 底','M 顶','多重顶','多重底','上升旗形','下降旗形','上升支撑趋势线','下降压力趋势线'}
            original = [{k:v for k,v in p.items() if k not in ('visible','group','span')}
                        for p in outcome[-1] if p['label'] in legacy]
            outcome = (*outcome[:-1],original)
            encoded = json.dumps(outcome,sort_keys=True)
            if ref:
                self.assertEqual(encoded, json.dumps(compare(ref),sort_keys=True))
            digest.update(encoded.encode())
            actual=outcome[0]
            if actual:
                hits += 1
        self.assertGreater(hits,25)
        # Frozen V1 with its own pattern and drawing implementations, for source-only test runs.
        self.assertEqual(digest.hexdigest(), 'b0ea09e6ee028c598528c2221c9bd44448c3918dd8d423bfa86ffb96dc19e3f6')
