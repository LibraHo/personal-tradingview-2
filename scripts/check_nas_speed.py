"""One small paired NAS run in each actual image, with no network or live DB."""
import hashlib
import json
import os
import socket
import sqlite3
import statistics
import sys
import time
from pathlib import Path

if {n for _, n in socket.if_nameindex()} != {'lo'} or os.getenv('DB_PATH') != '/tmp/speed.db':
    raise SystemExit('Needs a fresh offline tmpfs')
sys.path.insert(0, os.getcwd())
from app import main
from app.indicators import calculate


def measure(fn, rounds=11):
    fn()
    times = []
    for _ in range(rounds):
        t = time.perf_counter()
        result = fn()
        times.append((time.perf_counter()-t)*1000)
        time.sleep(.025)
    return result, round(statistics.median(times), 3)


def fingerprint(obj):
    def normalize(value):
        if isinstance(value, dict):
            return {k: normalize(v) for k,v in value.items()}
        if isinstance(value, list):
            return list(map(normalize, value))
        if isinstance(value, float):
            return round(value, 7)
        return value
    return hashlib.sha256(json.dumps(normalize(obj),sort_keys=True).encode()).hexdigest()[:16]


assert not Path(main.DB).exists()
main.init_db()
src = sqlite3.connect('file:/snapshot/market.sqlite3?immutable=1',uri=True)
for market, pattern, sample, period in [('US','US.%','US.AAPL','1m'), ('CN','SH.%','SH.600000','5m')]:
    scope, original = src.execute("""SELECT scope,symbol FROM bars WHERE symbol LIKE ?
       AND scope LIKE 'opend/qfq/%' AND mode='regular' AND period=?
       GROUP BY scope,symbol ORDER BY count(*) DESC,scope DESC,symbol LIMIT 1""", (pattern,period)).fetchone()
    rows = src.execute("""SELECT time,open,high,low,close,volume,turnover FROM bars
       WHERE scope=? AND symbol=? AND period=? AND mode='regular' ORDER BY time DESC LIMIT 1500""",
       (scope,original,period)).fetchall()
    key = (sample,period,'regular')
    with main.connect_db() as db:
        revision = main.scope_for(*key[:2])
        db.executemany("""INSERT INTO bars(scope,symbol,period,mode,time,open,high,low,close,volume,turnover)
             VALUES(?,?,?,?,?,?,?,?,?,?,?)""", [(revision,*key,*r) for r in rows])
        db.commit()
    bars, elapsed = measure(lambda: main.read_bars(key,3650,len(rows)))
    assert len(bars)==len(rows) and len(bars)>100
    project = [[b[k] for k in ('time','open','high','low','close','volume')] for b in bars]
    print('BENCH',market,'read',len(bars),elapsed,fingerprint(project),flush=True)
    for name in ['MACD','KDJ','BOLL']:
        result, elapsed = measure(lambda: calculate(bars, name, {}, 'session'))
        assert result
        print('BENCH',market,name,len(bars),elapsed,fingerprint(result),flush=True)
src.close()
