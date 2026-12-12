"""Registry replay, atomic claims and event persistence on simulated strategy monitors."""
import json
import os
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import threading
import unittest
from unittest.mock import patch


def replay(path):
    from app.strategy_store import StrategyStore
    from test_strategies import config
    from uuid import UUID
    output = []
    with patch('uuid.uuid4', return_value=UUID(int=42)), patch('time.time', return_value=1000.25):
        store = StrategyStore(path)
        created = store.save(config())
        sid = created['id']
        output.extend((created,store.list(),store.claim(sid,110)))
        running = store.start(sid,True,{'bar_time':100})
        output.append(running)
        for bar,rev,missed in [(100,2,False),(120,1,False),(120,2,False),(121,2,True),(121,2,True)]:
            output.append(store.claim(sid,bar,missed,rev))
        store.arm(sid,'simulated-owner','test','SIMULATE',2000)
        output.extend((store.get(sid),store.events(sid)))
        restarted = StrategyStore(path)
        output.extend((restarted.list(), restarted.claim(sid,121,True)))
        store.start(sid,False)
        output.append(store.save({**config(),'name':'回放','id':sid}))
        store.event(sid,'CHECK','下一根',{'bar':124,'values':[None,0,1.25]})
        output.extend((store.events(sid),store.list()))
        store.delete(sid)
        output.append(store.list())
        with sqlite3.connect(path) as db:
            output.append(list(db.execute('SELECT * FROM strategy_events')))
    return output


class StrategyStorageParity(unittest.TestCase):
    def setUp(self):
        from app.strategy_store import StrategyStore
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = str(Path(temp.name)/'monitor.db')
        self.store = StrategyStore(self.path)

    def test_published_v1_registry_sequence(self):
        root = Path(__file__).resolve().parents[1]
        def run(directory, use_rust):
            env = dict(os.environ, NAS_MARKET_RUST_STRATEGY_STORE=str(use_rust),
                       MARKET_DATA_PROVIDER='disabled',BROKER_PROVIDER='disabled',
                       PYTHONPATH=os.pathsep.join((str(directory),os.getenv('PYTHONPATH',''))))
            with tempfile.TemporaryDirectory() as work:
                return subprocess.check_output([sys.executable,str(Path(__file__).resolve()),
                    str(Path(work)/'registry.db')],cwd=directory,env=env)
        self.assertEqual(run(os.getenv('NAS_MARKET_V1_REFERENCE',root),0),run(root,1))

    def test_racing_claims_survive_restart_and_skip_audit_failure_rolls_back(self):
        from app.strategy_store import StrategyStore
        from test_strategies import config
        sid = self.store.save(config())['id']
        rev = self.store.start(sid,True,{'bar_time':100})['revision']
        barrier = threading.Barrier(8)
        def claim(_):
            worker = StrategyStore(self.path)
            barrier.wait(timeout=10)
            return worker.claim(sid,200,True,rev)
        with ThreadPoolExecutor(max_workers=8) as pool:
            self.assertEqual(sum(pool.map(claim,range(8))),1)
        restarted = StrategyStore(self.path)
        self.assertFalse(restarted.claim(sid,200,True,rev))
        self.assertEqual([x['kind'] for x in restarted.events(sid)],['SKIPPED'])
        with sqlite3.connect(self.path) as db:
            db.execute("CREATE TRIGGER reject_event BEFORE INSERT ON strategy_events BEGIN SELECT RAISE(ABORT,'audit failure'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'audit failure'):
            restarted.claim(sid,300,True,rev)
        self.assertEqual(restarted.get(sid)['last_bar'],200)
        with sqlite3.connect(self.path) as db:
            db.execute("DROP TRIGGER reject_event")
        self.assertTrue(restarted.claim(sid,300,True,rev))

    def test_grant_audit_failure_replacement_and_saved_revision(self):
        from app.strategy_store import StrategyStore
        from test_strategies import config
        sid=self.store.save(config())['id']
        self.store.start(sid,True,{'bar_time':100})
        with sqlite3.connect(self.path) as db:
            db.execute("CREATE TRIGGER reject_grant BEFORE INSERT ON strategy_events WHEN NEW.kind='ARMED' BEGIN SELECT RAISE(ABORT,'audit failure'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError,'audit failure'):
            self.store.arm(sid,'fixture','sim','SIMULATE',time.time()+90)
        self.assertIsNone(self.store.get(sid)['arm'])
        with sqlite3.connect(self.path) as db:
            db.execute('DROP TRIGGER reject_grant')
        self.store.arm(sid,'fixture','sim','SIMULATE',time.time()+90)
        previous=self.store.arms[sid]
        self.store.arm(sid,'another','sim','SIMULATE',time.time()+90)
        self.assertTrue(previous['cancelled'])
        self.assertNotIn('owner',self.store.get(sid)['arm'])
        current=self.store.arms[sid]
        StrategyStore(self.path).save({**config(),'id':sid})
        self.assertIsNone(self.store.get(sid)['arm'])
        self.assertTrue(current['cancelled'])

    def test_custom_sqlite_parameters_compatible_with_existing_connections(self):
        from test_strategies import config
        class Identifier:
            def __init__(self,text):self.text=text
            def __conform__(self,protocol):return self.text
        with patch.dict(sqlite3.adapters):
            sqlite3.register_adapter(str,lambda value:value+' *' if value=='已保存 · 未监控' else value)
            item=self.store.save(config())
            self.assertEqual(item['status'],'已保存 · 未监控 *')
            key=Identifier(item['id'])
            self.assertEqual(self.store.get(key)['id'],item['id'])
            self.store.start(key,True,{'bar_time':50})
            self.assertTrue(self.store.claim(key,60,True))
            self.store.event(key,'MARK','fixture',{'ok':True})
            self.assertEqual([r['kind'] for r in self.store.events(key)],['MARK','SKIPPED'])
            self.store.delete(key)
            self.assertEqual(self.store.list(),[])

    def test_monitor_caps_under_concurrent_writes(self):
        from app.strategy_store import StrategyStore
        from test_strategies import config
        def race(items, operation):
            barrier = threading.Barrier(len(items))
            def worker(item):
                store = StrategyStore(self.path)
                barrier.wait(timeout=10)
                try:
                    operation(store,item)
                except ValueError as exc:
                    return str(exc)
                return 'saved'
            with ThreadPoolExecutor(max_workers=len(items)) as pool:
                return list(pool.map(worker,items))
        for _ in range(14):
            self.store.save(config())
        counts = race(range(4),lambda store,i:store.save(config()))
        self.assertEqual(counts.count('最多保存 16 个策略'),2)
        ids = [row['id'] for row in self.store.list()]
        self.assertEqual(len(ids),16)
        for sid in ids[:7]:
            self.store.start(sid,True,{'bar_time':100})
        counts = race(ids[7:11],lambda store,sid:store.start(sid,True,{'bar_time':100}))
        self.assertEqual(counts.count('最多同时运行 8 个监控'),3)
        self.assertEqual(sum(row['enabled'] for row in self.store.list()),8)

    def test_event_history_caps_and_previous_schema(self):
        from test_strategies import config
        sid = self.store.save(config())['id']
        with sqlite3.connect(self.path) as db:
            db.execute("ALTER TABLE strategies ADD COLUMN legacy TEXT DEFAULT 'existing'")
            db.executemany("INSERT INTO strategy_events(strategy_id,created,kind,message,detail) VALUES(?,0,'k','m','{}')",[(sid,)]*1001)
        self.store.event(sid,'MARK','last')
        events = self.store.events(sid)
        self.assertEqual(self.store.get(sid)['legacy'],'existing')
        self.assertEqual(len(events),50)
        self.assertEqual((events[0]['kind'], events[-1]['id']),('MARK',953))
        with sqlite3.connect(self.path) as db:
            self.assertEqual(db.execute('SELECT count(*),min(id) FROM strategy_events').fetchone(),(1000,3))
        self.store.delete(sid)


if __name__ == '__main__':
    print(json.dumps(replay(sys.argv[1]),ensure_ascii=False))
