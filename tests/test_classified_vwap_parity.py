"""Replay the same snapshots and compare every response and persisted SQLite row."""
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
import unittest
from types import SimpleNamespace
from unittest.mock import patch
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
        # Persisted parameter variants may have been created by non-HTTP callers.
        for close in (True, False, -1, 780.5, '780', [780], {'end':780}, 10**200):
            label = repr(close)
            try:
                ingest('custom close '+label, [trade(20, day=days[-1])], session_close=close)
            except (TypeError, ValueError) as exc:
                history[symbol+'/custom close '+label] = ((type(exc).__name__, str(exc)), contents(connect))
        flows = []
        for i,t in enumerate(('2026-03-08 02:15:00','2026-11-01 01:15:00.999999','1965-12-31',
                              '2038-01-19T03:14:08','2026-11-27 09:31:00','2026-11-27T09:31:00.50',
                              '20261127T09:31:00+01:00','bad', '2026-W48-5')):
            flows.append(dict(capital_flow_item_time=t,in_flow=i,sml_in_flow=0,mid_in_flow='nan',
                              big_in_flow=i+0.125,super_in_flow='2.25',main_in_flow=i if i%2 else None))
        history[symbol+'/official'] = normalize_flow([{},*flows],symbol)
    history.update(service_replay(connect))
    return history


def service_replay(connect):
    from app import capital_flow as capital
    history, events = {}, []
    now, fault, ticks = [1.], [''], [[]]

    def frame(rows):
        return SimpleNamespace(to_dict=lambda fmt: rows)

    def get_flow(symbol, period_type):
        events.append(('flow', symbol, period_type))
        if fault[0]=='flow':
            raise ValueError('上游暂不可用'*120)
        return 0, frame([dict(capital_flow_item_time='2026-11-27 09:30', big_in_flow=5, super_in_flow=2)])

    def snapshot(codes):
        events.append(('snapshot', codes))
        if fault[0]=='snapshot':
            raise RuntimeError('no quote')
        return 0, frame([dict(last_price='123.5')])

    def calendar(market, start, end):
        events.append(('calendar', market, start, end))
        if fault[0]=='denied':
            return -1, 'calendar error'*40
        if fault[0]=='shape':
            return 0, {}
        if fault[0]=='empty':
            return 0, []
        return 0, frame([dict(time=start,trade_date_type=fault[0] or 'WHOLE')])

    ctx=SimpleNamespace(get_capital_flow=get_flow, get_market_snapshot=snapshot, request_trading_days=calendar)
    bridge=SimpleNamespace(lock=threading.Lock(), rate_limit=lambda:events.append('limit'), ensure=lambda:ctx,
                           ticker_feed=SimpleNamespace(read_ticks=lambda symbol:list(ticks[0])))
    service = capital.CapitalFlowService(bridge,connect)

    def capture(label, func, *args):
        events.clear()
        try:
            result=func(*args)
        except Exception as exc:
            result=(type(exc).__name__, str(exc))
        history['service/'+label] = (result, list(events), getattr(bridge,'last_activity',None),
                                     list(service.cache), list(service.calendar_cache))

    with patch.object(capital,'time',SimpleNamespace(time=lambda:1000.+now[0], monotonic=lambda:now[0])):
        for index,(age,error,cycle) in enumerate([(0,'','day'),(29.999,'flow','day'),(.001,'flow','day'),
                    (1,'','day'),(30,'snapshot','day'),(31,'','day'),(1,'flow','intraday')]):
            now[0]+=age
            fault[0]=error
            capture('age '+str(index), service.flow, 'us.aapl', cycle)
        fault[0]=''
        for i in range(19):
            capture('eviction '+str(i),service.flow,'US.S'+str(i),'intraday')
        for symbol in ['us.ß','SH.BK1','US..ONE','US.3','SH.600001','US.'+'A'*13]:
            capture('validate '+symbol,service.validate_symbol,symbol)
        for i,flag in enumerate(['denied','empty','shape','bad type','MORNING','WHOLE','']):
            fault[0]=flag
            day='2026-12-'+('09' if i<6 else '10')
            ticks[0]=[trade(1,day=day),trade(3,day=day,price=25),trade(2,day=day,price=50)]
            capture('calendar '+str(i),service.vwap,'us.abc')
        ticks[0]=[]
        capture('empty snapshot',service.vwap,'SH.600000')
        capture('partial limits',service.vwap,'US.ABC',10,None,20)
        capture('invalid cycle',service.flow,'SH.600000','week')
    return history


class ClassifiedVwapParity(unittest.TestCase):
    def test_v1_api_and_durable_rows(self):
        reference = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:
            self.skipTest('requires frozen V1 VWAP sources')
        root = Path(__file__).resolve().parents[1]
        def run(directory):
            env = dict(os.environ, PYTHONPATH=os.pathsep.join((str(directory),os.environ.get('PYTHONPATH',''))))
            return json.loads(subprocess.check_output([sys.executable,__file__,'replay'],cwd=directory,env=env))
        old, new = run(reference), run(root)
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
