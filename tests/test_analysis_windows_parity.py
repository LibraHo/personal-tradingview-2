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
                    self.assertEqual(replay(current,size,scenario),replay(old,size,scenario))
