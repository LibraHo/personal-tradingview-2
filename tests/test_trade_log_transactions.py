"""Simulated broker and disposable V1-compatible wallets only."""
from concurrent.futures import FIRST_COMPLETED, ThreadPoolExecutor, wait
from importlib import import_module
from pathlib import Path
import json
import os
import sqlite3
import sys
import tempfile
from threading import Barrier, Event
import time
from types import ModuleType
import unittest
from unittest.mock import patch
import uuid

from app import trading
from test_trading import FakeBroker


class TradeLogTransactions(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.order = dict(acc_id='987654321987654321', env='REAL', code='US.SNDK',
                          side='BUY', order_type='NORMAL', qty=10, price=100, session='RTH',
                          time_in_force='DAY', protection=dict(name='保护单', percent=2))
        self.key = str(uuid.uuid4())

    def open(self, path, broker, engine=trading.TradeEngine):
        client = engine(path, broker)
        client.unlock('owner', self.order['acc_id'], 'fixture')
        return client

    def test_protection_failure_rolls_back_before_dispatch_and_allows_retry(self):
        broker = FakeBroker()
        engine = self.open(self.root/'wallet', broker)
        preview = engine.preview('owner', self.order)['preview_id']
        with engine.db() as db:
            db.execute("CREATE TRIGGER fail_plan BEFORE INSERT ON protection BEGIN SELECT RAISE(ABORT,'plan failure'); END")
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'plan failure'):
            engine.commit('owner', preview, self.key)
        self.assertIsNone(engine.operation(self.key))
        self.assertEqual((engine.protections(), broker.rows), ([], []))
        with engine.db() as db:
            db.execute('DROP TRIGGER fail_plan')
        self.assertEqual(engine.commit('owner', preview, self.key)['state'], 'ACCEPTED')
        self.assertEqual(len(broker.rows), 1)

    def test_concurrent_reservations_duplicate_and_account_fence(self):
        for same_id in (True, False):
            with self.subTest(same_id=same_id):
                broker = FakeBroker()
                path = self.root/str(same_id)
                first, second = (self.open(path, broker) for _ in range(2))
                barrier = Barrier(2, timeout=5)
                dispatching, release = Event(), Event()
                def place(order, remark):
                    dispatching.set()
                    if not release.wait(5):
                        raise AssertionError('reservation held the writer lock during dispatch')
                    return FakeBroker.place(broker, order, remark)
                broker.place = place
                first.rate = second.rate = barrier.wait
                p1, p2 = (e.preview('owner', self.order)['preview_id'] for e in (first, second))
                # Both requests pass preflight before the first reservation is written.
                with ThreadPoolExecutor(2) as pool:
                    futures = [pool.submit(first.commit, 'owner', p1, self.key),
                               pool.submit(second.commit, 'owner', p2, self.key if same_id else str(uuid.uuid4()))]
                    try:
                        self.assertTrue(dispatching.wait(5))
                        done, _ = wait(futures, timeout=5, return_when=FIRST_COMPLETED)
                        self.assertEqual(len(done), 1)
                        if same_id:
                            self.assertEqual(next(iter(done)).result()['state'], 'SENDING')
                        else:
                            with self.assertRaisesRegex(trading.TradeError, '结果待核对'):
                                next(iter(done)).result()
                    finally:
                        release.set()
                    self.assertEqual([f.result()['state'] for f in futures if f not in done], ['ACCEPTED'])
                self.assertEqual(len(broker.rows), 1)
                self.assertEqual(len(first.protections()), 1)

    def test_restart_rolls_back_all_pauses_on_malformed_legacy_plan(self):
        broker = FakeBroker()
        engine = self.open(self.root/'wallet', broker)
        plan = dict(id='first', state='WAITING', acc_id=self.order['acc_id'], env='REAL', extra=['旧记录'])
        with engine.db() as db:
            db.execute('INSERT INTO protection VALUES (?,?)', ('first', json.dumps(plan).encode('utf-16')))
            db.execute('INSERT INTO protection VALUES (?,?)', ('invalid', '{}'))
        with self.assertRaises(KeyError):
            trading.TradeEngine(engine.path, broker)
        with engine.db() as db:
            raw = db.execute("SELECT data FROM protection WHERE id='first'").fetchone()[0]
            self.assertEqual(json.loads(raw), plan)
            db.execute("DELETE FROM protection WHERE id='invalid'")
        restarted = trading.TradeEngine(engine.path, broker)
        restored = restarted.protections(self.order['acc_id'], 'REAL')
        self.assertEqual(restored[0]['state'], 'PAUSED')
        self.assertEqual(restored[0]['extra'], plan['extra'])
        self.assertEqual(restarted.protections(self.order['acc_id'], 'SIMULATE'), [])
        self.assertFalse(broker.rows)

    def test_presets_read_legacy_encoding_and_write_failure(self):
        engine = self.open(self.root/'wallet', FakeBroker())
        with engine.db() as db:
            db.execute("INSERT INTO preferences VALUES ('presets',?)",
                       (json.dumps({'quantities': [3], 'stops': [5]}).encode('utf-16'),))
            db.execute("CREATE TRIGGER reject_preset BEFORE INSERT ON preferences BEGIN SELECT RAISE(ABORT,'preset failure'); END")
        prefs = engine.preferences()
        self.assertEqual(prefs['quantities'], [3])
        self.assertEqual(prefs['option_quantities'], [1, 2, 5])
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'preset failure'):
            engine.preferences({**prefs, 'quantities': [2]})
        self.assertEqual(engine.preferences(), prefs)

    def test_v1_restart_results_and_raw_rows(self):
        def exercise(engine_type, path):
            broker = FakeBroker()
            client = self.open(path, broker, engine_type)
            preview = client.preview('owner', self.order)['preview_id']
            broker.fail = True
            unknown = client.commit('owner', preview, self.key)
            with client.db() as db:
                db.execute("UPDATE operations SET state='SENDING' WHERE id=?", (self.key,))
            client = engine_type(path, broker)
            recovered = client.operation(self.key)
            reconciled = client.reconcile(self.key)
            replayed = client.commit('owner', preview, self.key)
            with client.db() as db:
                stored = [tuple(row) for row in db.execute('SELECT * FROM operations')]
                plans = [tuple(row) for row in db.execute('SELECT * FROM protection')]
            return unknown, recovered, reconciled, replayed, stored, plans, len(broker.rows)

        reference = trading.TradeEngine
        compatibility = patch.object(trading, '_native_trade_log', None)
        if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
            package = ModuleType('_trade_transaction_reference')
            package.__path__ = [str(Path(root)/'app')]
            with patch.dict(sys.modules, {package.__name__: package}):
                reference = import_module(package.__name__+'.trading').TradeEngine
                # Import on-demand modules while the package is registered.
                with patch('time.time', return_value=round(time.time())):
                    expected = exercise(reference, self.root/'v1')
                    actual = exercise(trading.TradeEngine, self.root/'v2')
        else:
            with patch('time.time', return_value=round(time.time())):
                with compatibility:
                    expected = exercise(reference, self.root/'v1')
                actual = exercise(trading.TradeEngine, self.root/'v2')
        self.assertEqual(actual, expected)
        self.assertEqual([r['state'] for r in actual[:4]], ['UNKNOWN', 'UNKNOWN', 'RECONCILED', 'RECONCILED'])
        self.assertEqual(actual[-1], 1)
