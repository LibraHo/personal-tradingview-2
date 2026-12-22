"""Reproduce the offline BTC 30m comparison. No network or raw OHLCV output.

The adapter below aligns the public Python snapshot API with the Rust extension.
No stroke, segment, center or trading rule is implemented by this script.
"""
import argparse
from collections import Counter
import csv
import hashlib
import io
import json
from pathlib import Path
import statistics
import sys
import zipfile

from benchmark_chan import current, external_input, report

DIGESTS = [
    'bb22fd3bccf134270c6f69bce6da3f95787ca4f23ed5f0e339654d03b7a87706',
    'b44a6ef4ed7f446d39a748118e91ad6575c214e0bb879367d62cc33d759ed630',
    'e5aaf15d5f2cc6424d94cfc2d8605f0906f1ce749f96db53758629513cf7351e',
]


def sample(folder):
    rows = []
    for month, expected in enumerate(DIGESTS, 1):
        path = folder / f'BTCUSDT-30m-2024-{month:02d}.zip'
        if not path.exists():
            path = folder / f'm{month:02d}.zip'
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f'Unexpected archive digest: {path.name}')
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            with archive.open(archive.namelist()[0]) as src:
                for r in csv.reader(io.TextIOWrapper(src)):
                    rows.append([int(r[0])//1000, *map(float, r[1:6])])
    if len(rows) != 4368 or any(y[0]-x[0] != 1800 for x,y in zip(rows,rows[1:])):
        raise ValueError('Expected Q1 2024 at 30-minute intervals')
    return rows


def geometry(rows, snapshot):
    a = report(current, rows)['analysis']
    b = snapshot(external_input(rows))
    if b['closed_bar_count'] != len(rows):
        raise ValueError('Unequal input coverage')
    idx = {r[0]:i for i,r in enumerate(rows)}
    def nas_legs(legs):
        return {(idx[x['from']], x['p0'], idx[x['to']], x['p1']):idx[x['known_bar']] for x in legs}

    # Third-party geometries use merged-bar coordinates. Obtain the actual
    # raw wick through each stroke's endpoint fractal, including for segments.
    def key(start, end):
        return (start['start_fractal']['extremum_raw_i'], start['geometry'][1],
                end['end_fractal']['extremum_raw_i'], end['geometry'][3])
    strokes = b['stroke_records']
    pens = {key(p,p):p['completed_at_raw_prefix']-1 for p in strokes}
    segments = {}
    for leg in b['confirmed_segments']:
        first, last = strokes[leg['start_bi']], strokes[leg['end_bi']]
        if tuple(leg['segment'][:4]) != (*first['geometry'][:2], *last['geometry'][2:4]):
            raise ValueError('Unrecognized external segment coordinates')
        segments[key(first,last)] = leg['confirmed_at_raw_prefix']-1
    # Only compare centers formed by segments. Depth numbers differ.
    centers = next((level['centers'] for level in a['levels'] if level['level']==1), [])
    left = {(idx[z['origin_time']],z['low'],z['high']):idx[z['known_bar']] for z in centers}
    right = {(z['start_i'],z['zd'],z['zg']):z['formation_observed_at_raw_i']
             for z in b['centers'] if z['level']==0}
    pairs = {'pens':(nas_legs(a['pens']),pens),
             'segments':(nas_legs(a['segments']),segments), 'segment_centers':(left,right)}
    counts = {'pens':(len(a['pens']),len(strokes)),
              'segments':(len(a['segments']),len(b['confirmed_segments'])),
              'segment_centers':(len(centers),sum(z['level']==0 for z in b['centers']))}
    for name, pair in pairs.items():
        if tuple(map(len,pair)) != counts[name]:
            raise ValueError('Ambiguous duplicate '+name)
        if name != 'segment_centers':
            for mapping in pair:
                for (i,p,j,q),known in mapping.items():
                    if not (0 <= i < j <= known < len(rows) and p in rows[i][2:4] and q in rows[j][2:4]):
                        raise ValueError('Raw endpoint or confirmation clock mismatch')
    return pairs


def check_clocks(rows, snapshot, full):
    # Independent black-box prefix calls. Report any mismatch, do not edit the data.
    mismatches = Counter()
    for n in range(1,len(rows)+1):
        now = geometry(rows[:n],snapshot)
        for name in ('pens','segments'):
            for side,label in enumerate(('nas','external')):
                expected = {k:v for k,v in full[name][side].items() if v<n}
                if now[name][side] != expected:
                    mismatches[f'{label}_{name}'] += 1
    return {'prefixes':len(rows),'mismatching_prefix_counts':dict(mismatches)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--engine',type=Path,required=True,help='Trusted Chanlun-Engine checkout')
    parser.add_argument('--archives',type=Path,required=True)
    parser.add_argument('--all-prefixes',action='store_true',help='Replay every full window bar by bar')
    parser.add_argument('--prefixes',action='store_true',help='Also replay the first full window bar by bar')
    parser.add_argument('--width',type=int,default=319)
    args = parser.parse_args()
    rows = sample(args.archives)
    if not 2 <= args.width <= len(rows):
        parser.error('Invalid width')
    sys.path.insert(0,str(args.engine.resolve()/'engine'))
    from product_adapter import snapshot
    totals, delays, windows = {}, [], []
    mismatches = Counter()
    checked = 0
    for start in range(0,len(rows)-args.width+1,args.width):
        block = rows[start:start+args.width]
        pairs = geometry(block,snapshot)
        stats = {}
        for name,(a,b) in pairs.items():
            shared = a.keys() & b.keys()
            lag = [a[k]-b[k] for k in shared]
            if name == 'pens':
                delays.extend(lag)
            counts = dict(nas=len(a),external=len(b),matched=len(shared),same_clock=lag.count(0),
                          nas_later=sum(t>0 for t in lag),nas_earlier=sum(t<0 for t in lag))
            totals.setdefault(name,Counter()).update(counts)
            stats[name] = counts
        if args.all_prefixes or (args.prefixes and start==0):
            checks = check_clocks(block,snapshot,pairs)
            checked += checks['prefixes']
            mismatches.update(checks['mismatching_prefix_counts'])
            stats['clock_check'] = checks
            print(f'Checked {checked} prefixes', file=sys.stderr, flush=True)
        windows.append(stats)
    result = dict(width=args.width,windows=windows,excluded_tail=len(rows)%args.width,
                  totals=totals,pen_median_lag_bars=statistics.median(delays) if delays else None)
    if checked:
        result['clock_check'] = dict(prefixes=checked,mismatching_prefix_counts=dict(mismatches))
    print(json.dumps(result,indent=2))


if __name__ == '__main__':
    main()
