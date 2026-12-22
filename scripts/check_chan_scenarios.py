"""Mirrored hand-constructed cases, no historical archive or network required."""
import argparse
import json
from pathlib import Path
import sys
import unittest

from benchmark_chan import current, external_input, report


def candles(sign):
    # Same corners and spacing as the Rust third-point lifecycle test.
    turns = [12,6,11,7,10,8,14,12,16,11]
    values = [9] + [v+(w-v)*step/4 for v,w in zip(turns,turns[1:]) for step in range(4)] + [11]
    return [[1704067200+i*1800,*([20+sign*v]*4),1] for i,v in enumerate(values)]


def run(snapshot=None):
    check = unittest.TestCase()
    cases = []
    for sign,kind in ((1,'三买'),(-1,'三卖')):
        bars = candles(sign)
        for n,nas_count in ((10,0),(11,1),(18,2),(19,3),(34,6),(35,7),(38,7)):
            r = bars[:n]
            a = report(current,r)['analysis']
            check.assertEqual(len(a['pens']),nas_count)
            check.assertEqual(len(a['centers']),int(n>=19))
            expected = [] if n<35 else [(kind, 'confirmed' if n<38 else 'invalid')]
            check.assertEqual([(p['kind'],p['state']) for p in a['signals']],expected)
            if a['signals']:
                p = a['signals'][0]
                check.assertEqual(p['known_bar'],bars[34][0])
                check.assertEqual(p['invalidated_at'],bars[37][0] if n==38 else None)
            row = dict(case=kind,bars=n,nas_pens=nas_count,nas_pen_centers=len(a['centers']),signals=expected)
            if snapshot:
                b = snapshot(external_input(r))
                check.assertEqual(b['closed_bar_count'],n)
                check.assertEqual(len(b['stroke_records']),nas_count)
                check.assertEqual(len(b['centers']),0)
                check.assertEqual(len(b['pattern_analysis']['patterns']),0)
                raw = {x[0]:i for i,x in enumerate(r)}
                left = [(raw[p['from']],p['p0'],raw[p['to']],p['p1']) for p in a['pens']]
                right = [(p['start_fractal']['extremum_raw_i'],p['geometry'][1],
                          p['end_fractal']['extremum_raw_i'],p['geometry'][3]) for p in b['stroke_records']]
                check.assertEqual(left,right)
                check.assertEqual([raw[p['known_bar']] for p in a['pens']],
                                  [p['completed_at_raw_prefix']-1 for p in b['stroke_records']])
                row.update(external_pens=len(right),external_segment_centers=0,external_patterns=0)
            cases.append(row)
    return cases


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--engine',type=Path,help='Optional trusted checkout of Chanlun-Engine v0.30.4')
    args = parser.parse_args()
    snapshot = None
    if args.engine:
        sys.path.insert(0,str(args.engine.resolve()/'engine'))
        from product_adapter import snapshot
    print(json.dumps(run(snapshot),ensure_ascii=False,indent=2))
