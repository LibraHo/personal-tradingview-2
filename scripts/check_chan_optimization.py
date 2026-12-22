"""Offline byte-for-byte regression and interleaved timing of trusted builds."""
import argparse
import importlib.util
import json
from pathlib import Path
from statistics import median
import sys
from time import perf_counter_ns

from benchmark_chan import current, external_input, report
from verify_chan_cross import sample


def load_build(label, path):
    spec = importlib.util.spec_from_file_location(label+'.nasmarket_scan_native',path.resolve())
    if not spec:
        raise ValueError(f'Cannot load {path.name} as a native extension')
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def check_rows(before, rows):
    # Cover the thirteen full windows and the shorter tail. At each cutoff
    # compare the entire serialized report, including both chart and audit.
    checked = 0
    for start in range(0,len(rows),319):
        block = rows[start:start+319]
        for n in range(1,len(block)+1):
            r = block[:n]
            old, new = before.history_anchors(r), current.history_anchors(r)
            if old != new:
                raise ValueError(f'Anchor mismatch at {start=} {n=}')
            args = r,new,'30m',True,False,len(new),True,True
            if before.chan_report(*args) != current.chan_report(*args):
                raise ValueError(f'Report mismatch at {start=} {n=}')
            checked += 1
    return checked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archives',type=Path,required=True)
    parser.add_argument('--before',type=Path,required=True,help='Pre-optimization Rust extension')
    parser.add_argument('--legacy',type=Path,help='Original NAS Rust extension')
    parser.add_argument('--engine',type=Path,help='Trusted external checkout')
    parser.add_argument('--runs',type=int,default=15)
    parser.add_argument('--check-prefixes',action='store_true')
    args = parser.parse_args()
    if args.runs < 1:
        parser.error('Positive runs required')
    rows = sample(args.archives)
    before = load_build('before',args.before)
    if args.legacy:
        legacy = load_build('legacy',args.legacy)
    if args.engine:
        sys.path.insert(0,str(args.engine.resolve()/'engine'))
        from product_adapter import snapshot
    result = {'runs':args.runs,'windows':[]}
    if args.check_prefixes:
        result['identical_json_prefixes'] = check_rows(before, rows)
    for count in (79,159,319,639,1440):
        r = rows[:count]
        calls = {}
        if args.legacy:
            calls['legacy'] = lambda: report(legacy,r)
        calls['before'] = lambda: report(before,r)
        calls['current'] = lambda: report(current,r)
        if args.engine:
            payload = external_input(r)
            calls['external'] = lambda: snapshot(payload)
        warmup = {name:fn() for name,fn in calls.items()}
        if warmup['before'] != warmup['current']:
            raise ValueError(f'Changed result at {count} bars')
        if args.legacy and warmup['legacy']['strokes']!=warmup['current']['strokes']:
            raise ValueError(f'Changed reference strokes at {count} bars')
        if args.engine and warmup['external']['closed_bar_count'] != count:
            raise ValueError('Different input coverage')
        measurements = {name:[] for name in calls}
        for i in range(args.runs):
            for name in (calls if i%2 else reversed(calls)):
                start = perf_counter_ns()
                calls[name]()
                measurements[name].append(perf_counter_ns()-start)
        times = {key:round(median(values)/1e6,4) for key,values in measurements.items()}
        result['windows'].append(dict(bars=count, median_ms=times, raw_ns=measurements))
    print(json.dumps(result,indent=2))


if __name__ == '__main__':
    main()
