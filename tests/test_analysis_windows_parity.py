"""Compare adaptive pagination, original price types and projected levels with frozen V1."""
from copy import deepcopy
from importlib.util import module_from_spec, spec_from_file_location
import json
import math
import os
from pathlib import Path
import unittest

from app import analysis_drawings as current


REFERENCE = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')


def replay(service, size, scenario):
    def bar(i):
        close = 90 + int(20*math.sin(i*.41))
        return [i, close-1, close+2, close-2, close, None if i%7==0 else 10]
    initial = [bar(i) for i in range(1000,1000+size)]
    if scenario == 'invalid rows':
        initial[::4] = [[r[0], 20, 3, 2, 4, 10] for r in initial[::4]]
    if scenario == 'integer price':
        for r in initial:
            r[1:5] = [10**36+n for n in r[1:5]]
    frame = dict(bars=initial, stale=scenario=='stale', series_revision='before', provider='cache', adjustment='none')
    original = deepcopy(frame)
    calls = []
    def older(cursor, need):
        calls.append([cursor, need])
        if scenario=='issue':
            return {'issue': 'closed'}
        count = 0 if scenario=='empty' else min(need, 2 if scenario=='page limit' else 83)
        rows = [bar(cursor-n) for n in range(count,0,-1)]
        if rows and scenario == 'duplicate':
            rows = rows[::-1] + [rows[0], bar(cursor), bar(cursor+1)]
        return {**frame, 'bars': rows, 'provider': 'changed' if scenario=='changed' else 'cache',
                'has_more': scenario!='exhausted' and len(calls)<15, 'stale': len(calls)==2,
                'next_before': {'missing cursor':None,'stuck':cursor,'empty':cursor-1}.get(scenario,cursor-count)}
    out = service.adaptive_strokes(frame,older)
    assert frame == original
    return json.dumps([calls,out,service.fibonacci_for_frame(frame)],ensure_ascii=False)


@unittest.skipUnless(REFERENCE, 'requires frozen V1')
class AnalysisWindows(unittest.TestCase):
    def test_pages_and_grid(self):
        spec=spec_from_file_location('app._frozen_window_analysis', Path(REFERENCE)/'app/analysis_drawings.py')
        old=module_from_spec(spec)
        spec.loader.exec_module(old)
        for size in (1,7,80,95):
            for scenario in ('normal','stale','changed','issue','invalid rows','duplicate','exhausted','empty',
                             'missing cursor','stuck','page limit','integer price'):
                with self.subTest(size=size,scenario=scenario):
                    calls,out,grid=json.loads(replay(current,size,scenario))
                    prior,baseline,old_grid=json.loads(replay(old,size,scenario))
                    self.assertEqual(grid,old_grid)
                    # V2 starts before the first valid confirmed bar in the last 80.
                    offset=max(0,size-80)
                    if scenario=='invalid rows' and size>1 and not offset%4:
                        offset+=1
                    self.assertEqual(calls[:len(prior)],[[t+offset,n] for t,n in prior])
                    self.assertLessEqual(len(calls),12)
                    self.assertTrue(all(a[0]>b[0] for a,b in zip(calls,calls[1:])))
                    counts=out['lookback']['counts']
                    self.assertEqual(counts,sorted(set(counts)))
                    self.assertLessEqual(counts[-1],639)
                    status={'issue':'unavailable','stuck':'unavailable','missing cursor':'unavailable',
                            'changed':'changed','empty':'page_limit','page limit':'page_limit',
                            'exhausted':'exhausted'}.get(scenario,'stable')
                    if scenario=='integer price' and size>1:
                        status='limit'
                    self.assertEqual(out['lookback']['status'],status)
                    if status=='stable':
                        self.assertGreaterEqual(counts[-1],319)
                    if status=='page_limit':
                        self.assertEqual(len(calls),12)
                    if calls==prior:
                        self.assertEqual(out['evaluated'],baseline['evaluated'])
                        self.assertEqual(out['stale'],baseline['stale'])
                    for proposal in out['proposals']:
                        lines=proposal['lines']
                        for line in lines:
                            a,b=line['points']
                            self.assertLess(a['time'],b['time'])
                            self.assertLess(b['time'],1000+size-1)
                        for left,right in zip(lines,lines[1:]):
                            self.assertEqual(left['points'][1],right['points'][0])
                    if scenario=='stale':
                        self.assertTrue(out['stale'])
