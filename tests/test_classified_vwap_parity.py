"""Replay the same snapshots and compare every response and persisted SQLite row."""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
from pathlib import Path


TABLES = {
    'classified_vwap_state': 'symbol,config,day',
    'classified_vwap_minutes': 'symbol,config,day,segment,time,size,direction',
    'classified_vwap_daily_basis': 'symbol,thresholds,day',
}


def database(path):
    @contextmanager
    def connect():
        with closing(sqlite3.connect(path)) as db, db:
            db.row_factory = sqlite3.Row
            yield db
    return connect


def contents(connect):
    with connect() as db:
        return {name: [list(row) for row in db.execute(f'SELECT * FROM {name} ORDER BY {order}')]
                for name, order in TABLES.items()
                if db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)).fetchone()}


def trade(seq, clock='09:30:00', day='2026-11-27', **fields):
    return dict(dict(sequence=str(seq), time=day+' '+clock, price=17.25, volume=10.5,
                     turnover=181.125, type='AUTO_MATCH', direction='buy'), **fields)


def replay(path):
    from app.capital_flow import ClassifiedVwapStore, normalize_flow
    history = {}
    connect = database(path)
    for symbol in ('US.AAPL', 'SH.600519'):
        def ingest(label, ticks, **kwargs):
            result = ClassifiedVwapStore(connect).ingest(symbol, ticks, **kwargs)
            history[symbol+'/'+label] = (result, contents(connect))
        ingest('empty', [])
        days = ['2026-11-26', '2026-11-27', '2026-12-07']
        times = ['09:29:59.999999','09:30:00','11:30:00','11:30:00.000001','12:59:59',
                 '13:00:00','13:00:00.000001','14:59:59','15:00:00','15:00:00.000001',
                 '15:59:59.999999','16:00:00','16:00:00.000001']
        ticks = [trade(i, t, direction=['SELL','buy','unknown'][i%3]) for i,t in enumerate(times)]
        for amount in (9999.99,10000,40000,49999.99,50000,199999.99,200000,1000000,0,'N/A','nan'):
            ticks.append(trade(len(ticks), turnover=amount))
        ticks.extend([trade('0002',price=10,volume=100),trade('٠٠٣',direction='sell'),
                      trade('²'),trade('-1'),{},trade(31,type='AUCTION'),trade(32,volume=None),
                      trade(33,time='invalid'),trade(34,'11:00:00',day=days[0]),
                      trade(35,time='20261127T09:34:12.1234567+03:00')])
        ingest('mixed',ticks)
        for side in ('buy','sell','all'):
            ingest(side,ticks[::-1]+[trade(36, '09:35:01',direction=side)],direction=side)
        big = 10**94
        ingest('gap',[trade(big+5),trade(big),trade(big+2,direction='SELL')])
        ingest('overlap after restart',[trade(big+5),trade(big+6, '09:30:01.123456')])
        for close in (780,960,780):
            ingest(f'close {close} after {len(history)}',ticks,session_close=close)
        ingest('new limits',ticks,thresholds=(100,1000,10000))
        ingest('empty retains daily',[])
        ingest('prune',[trade(1,day=days[-1]),trade(big,day=days[1])])
        ingest('post prune',[])
        flows = []
        for i,t in enumerate(('2026-03-08 02:15:00','2026-11-01 01:15:00.999999','1965-12-31',
                              '2038-01-19T03:14:08','2026-11-27 09:31:00','2026-11-27T09:31:00.50',
                              '20261127T09:31:00+01:00','bad', '2026-W48-5')):
            flows.append(dict(capital_flow_item_time=t,in_flow=i,sml_in_flow=0,mid_in_flow='nan',
                              big_in_flow=i+0.125,super_in_flow='2.25',main_in_flow=i if i%2 else None))
        history[symbol+'/official'] = normalize_flow([{},*flows],symbol)
    return history


class ClassifiedVwapParity(unittest.TestCase):
    def test_v1_api_and_durable_rows(self):
        from app import capital_flow
        if capital_flow._native_batch is None:
            self.skipTest('native VWAP is disabled')
        self.assertTrue(all((capital_flow._native_daily,capital_flow._native_minutes,capital_flow._native_flow)))
        root = Path(__file__).resolve().parents[1]
        def run(directory,native):
            env = dict(os.environ,NAS_MARKET_RUST_CAPITAL=str(int(native)),
                       PYTHONPATH=os.pathsep.join((str(directory),os.environ.get('PYTHONPATH',''))))
            return json.loads(subprocess.check_output([sys.executable,__file__,'replay'],cwd=directory,env=env))
        old = run(os.getenv('NAS_MARKET_V1_REFERENCE',root),False)
        new = run(root,True)
        self.assertEqual(new.keys(),old.keys())
        for step in old:
            with self.subTest(step=step):
                self.assertEqual(new[step],old[step])

    def test_independent_connections_and_failed_batch_retry(self):
        from app.capital_flow import ClassifiedVwapStore
        with tempfile.TemporaryDirectory() as tmp:
            connect = database(Path(tmp)/'vwap.sqlite')
            stores = [ClassifiedVwapStore(connect) for _ in range(2)]
            first = trade(1)
            stores[0].ingest('US.TEST',[first])
            trades = [trade(i) for i in range(1,201)]
            barrier = threading.Barrier(2)
            def ingest(store):
                barrier.wait(timeout=10)
                return store.ingest('US.TEST',trades)
            with ThreadPoolExecutor(2) as pool:
                results = list(pool.map(ingest,stores))
            self.assertEqual(results[0],results[1])
            self.assertEqual(results[0]['sample_count'],200)
            self.assertEqual(results[0]['daily_points'][0]['weights']['全部']['volume'],2100.)
            before = contents(connect)
            with connect() as db:
                db.execute("""CREATE TRIGGER fail_second BEFORE INSERT ON classified_vwap_minutes
                    WHEN NEW.direction='SELL' BEGIN SELECT RAISE(ABORT,'simulated failure'); END""")
            retry = [trade(301),trade(302,direction='SELL')]
            with self.assertRaisesRegex(sqlite3.IntegrityError,'simulated failure'):
                stores[1].ingest('US.TEST',retry)
            self.assertEqual(contents(connect),before)
            with connect() as db:
                db.execute('DROP TRIGGER fail_second')
            result = stores[0].ingest('US.TEST',retry)
            self.assertEqual(result['sample_count'],2)
            self.assertTrue(result['gap'])


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    with tempfile.TemporaryDirectory() as tmp:
        print(json.dumps(replay(Path(tmp)/'vwap.sqlite')))
