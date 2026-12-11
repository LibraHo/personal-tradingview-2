"""Time the extended-session part of a scan on a fixed intraday snapshot."""
import argparse
from datetime import date, datetime, timedelta
import hashlib
import importlib
import json
from pathlib import Path
import statistics
import sys
import time
from types import ModuleType
from zoneinfo import ZoneInfo


def fixture(symbols, size):
    days={}
    day=date(2026,2,2)
    times=[]
    tz=ZoneInfo('America/New_York')
    while len(times)<size:
        if day.weekday()<5:
            kind='MORNING' if len(days)%11==0 else 'WHOLE'
            days[day.isoformat()]=kind
            start=datetime.combine(day,datetime.min.time(),tz)
            for hour in range(-4,17 if kind=='MORNING' else 20):
                times.append(int((start+timedelta(hours=hour+1)).timestamp()))
        day+=timedelta(days=1)
    batches=[]
    for symbol in range(symbols):
        rows=[]
        for j,t in enumerate(times[:size]):
            value=5+(symbol+j)%31/10
            rows.append({'time':t,'bar_label':'end','open':value,'high':value+0.5,'low':value-0.75,
                         'close':value+0.2,'volume':j+1,'turnover':(j+1)*value})
        batches.append(rows)
    return days,batches,times[size-1]


def measure(module,days,batches,now,verify):
    digest=hashlib.sha256()
    counts=[]
    start=time.perf_counter()
    for i,rows in enumerate(batches):
        spans=module.us_segments(days,'extended' if i%2 else 'all')
        bars=module.extended_bars(rows,'240m',spans,now,True)
        counts.append(len(bars))
        if verify:
            digest.update(json.dumps(bars,separators=(',',':'),allow_nan=False).encode())
    return 1000*(time.perf_counter()-start),counts,digest.hexdigest()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',required=True,type=Path)
    parser.add_argument('--symbols',default=128,type=int)
    parser.add_argument('--bars',default=512,type=int)
    parser.add_argument('--rounds',default=6,type=int)
    args=parser.parse_args()
    if min(args.symbols,args.bars,args.rounds)<1:
        parser.error('symbols, bars and rounds must be positive')
    package=ModuleType('_v1_extended_benchmark')
    package.__path__=[str(args.v1.resolve()/'app')]
    sys.modules[package.__name__]=package
    reference=importlib.import_module(package.__name__+'.scan_session_data')
    sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
    from app import scan_session_data
    versions={'v1':reference,'v2':scan_session_data}
    data=fixture(args.symbols,args.bars)
    _,counts,digest=measure(reference,*data,True)
    if measure(scan_session_data,*data,True)[1:]!=(counts,digest):
        raise RuntimeError('extended session results differ')
    timings={name:[] for name in versions}
    for i in range(args.rounds):
        for name in (list(versions) if i%2==0 else list(reversed(versions))):
            ms,actual_counts,_=measure(versions[name],*data,False)
            assert actual_counts==counts
            timings[name].append(round(ms,2))
    print(json.dumps(dict(symbols=args.symbols,input_bars=args.symbols*args.bars,output_bars=sum(counts),
                          sha256=digest,elapsed_ms=timings,median_ms={k:statistics.median(v) for k,v in timings.items()}),indent=2))


if __name__=='__main__':
    main()
