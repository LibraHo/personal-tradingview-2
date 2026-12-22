"""Offline interop benchmark. Input is closed 30m bars, Unix *opening* seconds, OHLCV.

No market data download, broker access or raw prices in the output. The optional
external checkout and prior PyO3 module are executable code. Use trusted builds.
"""
import argparse
import csv
from datetime import datetime, timezone
import importlib.util
import json
from pathlib import Path
from statistics import median
import sys
from time import perf_counter_ns

import nasmarket_scan_native as current


def report(module, rows):
    anchors = module.history_anchors(rows)
    return json.loads(module.chan_report(rows, anchors, '30m', True, False, len(anchors), True, True))


def external_input(rows):
    bars = [dict(timestamp=datetime.fromtimestamp(t + 1800, timezone.utc).isoformat(),
                 open=o, high=h, low=l, close=c, volume=v) for t,o,h,l,c,v in rows]
    return dict(meta=dict(timeframe='30m', timezone='UTC', adjustment='none',
                          timestamp_semantics='bar_close', instrument_id='OFFLINE'),
                bars=bars, as_of=bars[-1]['timestamp'])


def compare(rows, evidence, other):
    if other['closed_bar_count'] != len(rows):
        raise ValueError('Different closed bar counts')
    index = {x[0]:i for i,x in enumerate(rows)}
    a = {(index[p['from']],p['p0'],index[p['to']],p['p1']):index[p['known_bar']]
         for p in evidence['pens']}
    b = {(p['start_fractal']['extremum_raw_i'],p['geometry'][1],
          p['end_fractal']['extremum_raw_i'],p['geometry'][3]):p['completed_at_raw_prefix']-1
         for p in other['stroke_records']}
    delta = [a[key]-b[key] for key in a.keys() & b.keys()]
    return dict(external_pens=len(b), matched=len(delta), nas_later=sum(t>0 for t in delta),
                nas_earlier=sum(t<0 for t in delta), external_segments=len(other['confirmed_segments']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--engine',type=Path,help='Trusted checkout of noahnan-max/Chanlun-Engine')
    parser.add_argument('--baseline',type=Path,help='Prior trusted libnasmarket_scan_native.so')
    parser.add_argument('--runs',type=int,default=9)
    parser.add_argument('--sizes',nargs='+',type=int,default=[79,159,319,639,1440])
    args = parser.parse_args()
    if args.runs < 1 or min(args.sizes) < 1:
        parser.error('Positive sizes and runs required')
    if args.baseline:
        spec = importlib.util.spec_from_file_location('baseline.nasmarket_scan_native',args.baseline.resolve())
        baseline = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(baseline)
    if args.engine:
        sys.path.insert(0,str(args.engine.resolve()/'engine'))
        from product_adapter import snapshot
    rows = [[int(r[0]),*map(float,r[1:6])] for r in csv.reader(sys.stdin)]
    if not rows or any(len(r)!=6 for r in rows) or any(b[0]-a[0]!=1800 for a,b in zip(rows,rows[1:])):
        parser.error('Expected consecutive 30m rows with opening time and OHLCV')
    if len(rows)<min(args.sizes):
        parser.error('No requested window fits this input')
    for count in args.sizes:
        if len(rows)<count:
            continue
        r = rows[:count]
        calls = {}
        if args.baseline:
            calls['baseline'] = lambda: report(baseline,r)
        calls['nas'] = lambda: report(current,r)
        if args.engine:
            payload = external_input(r)
            calls['external'] = lambda: snapshot(payload)
        results = {name:fn() for name,fn in calls.items()}
        a = results['nas']['analysis']
        row = dict(bars=count, runs=args.runs, engine=a['engine_version'],
                   pens=len(a['pens']), segments=len(a['segments']))
        if args.engine:
            row.update(compare(r,a,results['external']))
        if args.baseline:
            row['same_reference_strokes'] = results['baseline']['strokes']==results['nas']['strokes']
        times = {key:[] for key in calls}
        for i in range(args.runs):
            for name in (calls if i%2 else reversed(calls)):
                start = perf_counter_ns()
                calls[name]()
                times[name].append((perf_counter_ns()-start)/1e6)
        row['median_ms'] = {name:round(median(values),3) for name,values in times.items()}
        print(json.dumps(row),flush=True)


if __name__ == '__main__':
    main()
