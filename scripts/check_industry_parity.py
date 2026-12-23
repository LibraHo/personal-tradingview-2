import argparse
import importlib.util
import json
import random
import sqlite3
import statistics
import time
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from datetime import datetime
from types import SimpleNamespace
from zoneinfo import ZoneInfo
from app import industry_liquidity as new
parser=argparse.ArgumentParser(description='Check exact offline JSON/exception parity with the old V2 industry engine; optional fixture microbenchmark.')
parser.add_argument('--baseline-source', type=Path, required=True, help='checkout of V2 before industry migration (61e2ddc)')
parser.add_argument('--benchmark', action='store_true')
args=parser.parse_args()
spec=importlib.util.spec_from_file_location('prior_industry',args.baseline_source/'app/industry_liquidity.py')
old=importlib.util.module_from_spec(spec);spec.loader.exec_module(old)
rng=random.Random(20261223)
now=datetime(2026,12,8,15,15,tzinfo=ZoneInfo('Asia/Shanghai'))
checks=0

def encode(fn,*args):
    try:return ('ok',json.dumps(fn(*args),ensure_ascii=False,allow_nan=True))
    except Exception as ex:return ('error',type(ex).__name__,str(ex))

def run(a,b):
    global checks
    assert a==b,(a,b)
    checks+=1

def fixture(pages,rows):
    items=[]
    for i in range(pages):
        items.append(dict(rows=[dict(symbol=f'{i}-{j}',turnover=rng.choice([None,0,1,123.25,1e9,-2,float('nan')]),name=rng.choice(['行',None,'']),change=rng.choice([0,None,1.2])) for j in range(rows)],source='opend',total=pages*rows,next_page=i+1 if i+1<pages else ''))
    return items

for i in range(400):
    pages=fixture(rng.randrange(1,5),rng.randrange(1,8))
    if i%7==0:pages[-1]['rows'][0]['symbol']=pages[0]['rows'][0]['symbol'] if len(pages)>1 else ''
    if i%13==0:pages[-1]['updated']=now.timestamp()-3600;pages[-1]['provider']='eastmoney'
    if i%17==0:pages[-1]['total']=10**100
    if i%19==0 and len(pages)>1:pages[-1]['source']='other'
    if i%23==0:pages[-1]['next_page']=1
    radar=SimpleNamespace(heatmap=lambda _m,_k,p:pages[p or 0])
    run(encode(old.snapshot,radar,'CN',now),encode(new.snapshot,radar,'CN',now))

for i in range(120):
    db=sqlite3.connect(':memory:');db.execute(old.DDL)
    for date in range(1,rng.randrange(2,30)):
        rows={f'{k}':dict(symbol=str(k),name='行业',turnover=rng.choice([1,2,0,None,123.25]),share=.02,rise=rng.choice([0,None,1])) for k in rng.sample(range(6),rng.randrange(1,7))}
        db.execute('INSERT INTO industry_daily VALUES(?,?,?,?,?)',('CN',f'2026-12-{date:02}',rng.choice(['opend','eastmoney']),date,json.dumps(rows,ensure_ascii=False)))
    db.commit();run(encode(old.history,lambda:db,'CN'),encode(new.history,lambda:db,'CN'));db.close()

for i in range(110):
    code='BK1234'
    lines=[f'2026-12-{j:02},{rng.choice([0,-5,-5.25,"-","", "nan", "inf"])}' for j in range(1,rng.randrange(2,29))]
    data=dict(code='BK2222' if i%13==0 else code,klines=lines)
    run(encode(old._flow_rows,code,data),encode(new._flow_rows,code,data))

# Timings of pure offline fixture only; binary optimization depends on the selected extension.
if not args.benchmark:
    print(json.dumps(dict(exact_json_and_exception_checks=checks)))
    sys.exit(0)
pages=fixture(20,40)
radar=SimpleNamespace(heatmap=lambda _m,_k,p:pages[p or 0])
for fn in [old.snapshot,new.snapshot]:
    for _ in range(5):fn(radar,'CN',now)
results=[]
for rep in range(7):
    vals=[]
    for fn in ([old.snapshot,new.snapshot] if rep%2==0 else [new.snapshot,old.snapshot]):
        begin=time.perf_counter()
        for _ in range(30):fn(radar,'CN',now)
        vals.append((time.perf_counter()-begin)*1000/30)
    results.append(vals if rep%2==0 else vals[::-1])
print(json.dumps(dict(exact_json_and_exception_checks=checks,fixture='20 pages x 40 rows, alternated 7 repetitions x 30 snapshots',python_ms=statistics.median(x[0] for x in results),rust_ms=statistics.median(x[1] for x in results),samples_ms=results),indent=2))
