"""Replay V1 and Rust directory responses against one cloud-local SQLite fixture."""
import argparse
from contextlib import contextmanager, closing
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import sqlite3
from statistics import median
import sys
import tempfile
from time import perf_counter
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from app import stock_search as native


def seed(db):
    db.executescript("""
        CREATE TABLE symbol_names(symbol TEXT PRIMARY KEY, name TEXT, updated REAL);
        CREATE TABLE symbol_kinds(symbol TEXT PRIMARY KEY, kind TEXT);
        CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT);
    """)
    names = [('SH.560780','半导设备','etf'), ('SZ.159516','半导体材料','etf'),
             ('SH.000001','上证指数','index'), ('SZ.000001','平安银行','stock'),
             ('US.BRK.B','Berkshire Hathaway','stock'), ('US.AAPL','苹果','stock'),
             ('SH.600001','退市旧名','inactive'), ('US.NULL','未分类',None)]
    for i in range(6000):
        names.extend([(f'SH.{600100+i}', f'华夏行业 {i}', 'stock'),
                      (f'SZ.{159600+i}', f'行业精选{i}ETF', 'etf'),
                      (f'US.B{i:05}', f'Cloud Equity {i}', 'etf' if i%7 == 0 else 'stock')])
    db.executemany('INSERT INTO symbol_names VALUES(?,?,0)',[(s,n) for s,n,_ in names])
    db.executemany('INSERT INTO symbol_kinds VALUES(?,?)',[(s,k) for s,_,k in names if k])
    return len(names)


def verify(reference, path):
    @contextmanager
    def connect():
        with closing(sqlite3.connect(path)) as db, db:
            yield db

    with connect() as db:
        rows = seed(db)
    queries = ['',' ', 'sh.000001','000001','sz.159516','560780','半导体设ETF','半体备etf','设ETF','ETF',
               '行业精选2','行业','  华\t夏 ', 'etfETF','%','_','退市旧名','云端','B000', 'AAPL','US.NULL',
               'BeRkShIrE HAThaway','cloud equity','00009','12345','\x1c苹果\u3000','ß','ǰ']
    old = None
    if reference:
        spec = importlib.util.spec_from_file_location('reference_stock_search', reference/'app/stock_search.py')
        old = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(old)
    bridge1,bridge2 = [SimpleNamespace(refreshing_directories={'symbol_directory.US','symbol_directory.SZ.ETF'}) for _ in range(2)]
    def replay(service,bridge,requests):
        return [service.search_directory(bridge,connect,q,limit=limit,market=m) for m,q,limit in requests]
    requests = [(m,q,n) for m in ['CN','US'] for q in queries for n in [1,2,12,20]]
    digest = sha256()
    for fresh in (False,True):
        if fresh:
            with connect() as db:
                db.executemany('INSERT INTO settings VALUES(?,?)',[(k,'9000000000') for k in native.DIRECTORIES])
                db.execute("UPDATE symbol_names SET name='Cloud Equity Changed' WHERE symbol='US.AAPL'")
                db.execute("UPDATE symbol_kinds SET kind='inactive' WHERE symbol='SH.560780'")
        actual=replay(native,bridge2,requests)
        if old:
            expected=replay(old,bridge1,requests)
            for request,left,right in zip(requests,expected,actual):
                assert left==right,(request,left,right)
        digest.update(json.dumps(actual,sort_keys=True,ensure_ascii=False).encode())
    assert digest.hexdigest() == '21fd8097a5106176d82e9e7bf4d576ea52db3535c996d939bbbe1d37c0c07a0a'
    print(f'{rows:,} rows, {2*len(requests)} responses, frozen V1 SHA-256 {digest.hexdigest()}')
    if old is None:
        return
    # Warm snapshots. Each timed request still checks its SQLite directory version and freshness.
    bench=[(m,q,12) for m in ('US','CN') for q in queries if q.strip()]
    durations=[[],[]]
    for i in range(5):
        for j in ([0,1] if i%2==0 else [1,0]):
            service,bridge=[(old,bridge1),(native,bridge2)][j]
            start=perf_counter()
            replay(service,bridge,bench)
            durations[j].append(1000*(perf_counter()-start))
    a,b=map(median,durations)
    print(f'{len(bench)} warm searches per round, five-round median: V1 {a:.2f} ms, Rust {b:.2f} ms ({(1-b/a)*100:.1f}% less time)')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path,default=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'),
                        help='frozen V1 checkout for differential replay and timings; the frozen response digest is always verified')
    args=parser.parse_args()
    if native.SymbolDirectory is None:
        parser.error('install the Rust extension containing SymbolDirectory')
    with tempfile.TemporaryDirectory() as temp:
        verify(args.v1,Path(temp)/'fixture.sqlite')
