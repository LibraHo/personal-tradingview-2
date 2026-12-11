"""Compare the public plan routes, canonical SQLite bytes and retry behavior with V1."""
import importlib
import sqlite3
import tempfile
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, ExitStack
from pathlib import Path
from unittest.mock import patch

from fastapi import APIRouter, FastAPI
from fastapi.testclient import TestClient

from app import ledger
from test_order_preview_parity import legacy


class LedgerPlanParity(unittest.TestCase):
    def replay(self, module, path):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db:
                db.row_factory = sqlite3.Row
                with db:
                    yield db

        app = FastAPI()
        router = APIRouter(prefix='/api/v1/review')
        kwargs = {'read_path': lambda db: path} if module is ledger else {}
        module.install(app, router, connect, **kwargs)
        app.include_router(router)
        plan_id = '0' * 31 + '1'
        clock = '2026-11-19T01:00:00.000000+00:00'
        body = dict(symbol='US.SNDK', period='15m', side='BUY', trigger='回踩👁', stop=.000001,
                    details={'entry_note':'回踩👁','risk':{'note':'x\ny'}})
        create = dict(body, request_id='create')
        events = []
        with ExitStack() as stack:
            client = stack.enter_context(TestClient(app, raise_server_exceptions=False))
            stack.enter_context(patch.object(module, 'now', return_value=clock))
            stack.enter_context(patch.object(module.uuid, 'uuid4', return_value=uuid.UUID(int=1)))
            if module is ledger:
                save = stack.enter_context(patch.object(module, '_native_save_plan', wraps=module._native_save_plan))
                delete = stack.enter_context(patch.object(module, '_native_delete_plan', wraps=module._native_delete_plan))
                fallback = stack.enter_context(patch.object(module, 'save_plan', wraps=module.save_plan))

            def request(method, suffix, data=None, agent=False):
                prefix = '/api/v1/review/ledger/plans' if agent else '/api/review/ledger/plans'
                response = client.request(method, prefix + suffix, params={'market':'US'}, json=data)
                return response.status_code, response.json() if response.status_code != 500 else response.text

            def record(*args):
                events.append(request(*args))
                with connect() as db:
                    events.append(tuple(tuple(map(tuple, db.execute('SELECT * FROM ' + table + ' ORDER BY rowid')))
                                        for table in ('ledger_plans', 'ledger_requests', 'ledger_plan_bars',
                                                      'ledger_plan_daily', 'ledger_plan_daily_status')))
            record('POST', '', create)
            record('POST', '', create, True)
            record('POST', '', {**create, 'trigger':'不同'})
            suffix = '/' + plan_id
            edit = {k:v for k,v in body.items() if k != 'details'}
            edit.update(revision=1, request_id='edit', trigger='保留旧结构，修改理由')
            record('PUT', suffix, edit)
            record('PUT', suffix, edit)
            record('PUT', suffix, {**edit, 'request_id':'stale'})
            record('PUT', suffix, {**edit, 'revision':2})
            record('PUT', suffix, {**edit, 'revision':2,'request_id':'wrong-side','side':'SELL'})
            record('PUT', '/absent', edit)
            record('PUT', '/absent', {**edit,'request_id':None})
            # Concurrent identical edits must return the same revision and leave one receipt.
            with ThreadPoolExecutor(max_workers=4) as executor:
                futures = [executor.submit(request, 'PUT', suffix, {**edit, 'revision':2,'request_id':'race'})
                           for _ in range(4)]
                outcomes = [f.result() for f in futures]
                self.assertEqual([x[0] for x in outcomes], [200]*4)
                events.extend(outcomes)
            with connect() as db:
                db.execute("CREATE TRIGGER reject_revision BEFORE INSERT ON ledger_plans BEGIN SELECT RAISE(ABORT,'failure'); END")
            record('PUT', suffix, {**edit,'revision':3,'request_id':'retry'})
            with connect() as db:
                db.execute('DROP TRIGGER reject_revision')
            record('PUT', suffix, {**edit,'revision':3,'request_id':'retry','details':None})
            with connect() as db:
                db.execute('INSERT INTO ledger_plan_daily_status VALUES(?,?,?,?,?)', ('US',plan_id,'2026-11-19',clock,''))
                db.execute('CREATE TABLE review_ledger_refs(market,kind,record_id)')
                db.execute('INSERT INTO review_ledger_refs VALUES(?,?,?)',('US','plan',plan_id))
            record('DELETE', suffix)
            with connect() as db:
                db.execute('DELETE FROM review_ledger_refs')
                db.execute("CREATE TRIGGER reject_remove BEFORE DELETE ON ledger_plans BEGIN SELECT RAISE(ABORT,'failure'); END")
            record('DELETE', suffix)
            with connect() as db:
                db.execute('DROP TRIGGER reject_remove')
            record('DELETE', suffix)
            record('DELETE', suffix)
            record('POST', '', create)
            if module is ledger:
                self.assertGreater(save.call_count, 10)
                self.assertEqual(delete.call_count, 4)
                fallback.assert_not_called()
            # Old archive containing UTF-16 SQLite blobs takes the original decoder path.
            with connect() as db:
                db.execute('UPDATE ledger_plans SET value=? WHERE id=?',
                           (db.execute('SELECT value FROM ledger_plans WHERE id=?',(plan_id,)).fetchone()[0].encode('utf-16'),plan_id))
            record('PUT', suffix, {**edit, 'request_id':'legacy'})
        return events

    def test_plan_revisions_and_atomic_receipts(self):
        old = importlib.import_module(legacy().__package__ + '.ledger')
        with tempfile.TemporaryDirectory() as tmp:
            v1 = self.replay(old, Path(tmp) / 'v1.db')
            v2 = self.replay(ledger, Path(tmp) / 'v2.db')
            self.assertEqual(len(v1), len(v2))
            for i, (expected, actual) in enumerate(zip(v1,v2)):
                with self.subTest(observation=i):
                    self.assertEqual(actual, expected)
