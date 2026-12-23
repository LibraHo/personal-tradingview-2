"""Two independent browser clients sharing a disposable market database."""
import asyncio
import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager, closing
from types import SimpleNamespace

from fastapi import FastAPI, HTTPException
from fastapi.testclient import TestClient
from app.scan_api import install
from app.transport import market_worker
from nasmarket_scan_native import worker_call, worker_reply


class SharedInbox(unittest.TestCase):
    def test_monotone_shared_progress_and_late_arrival(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())

        @contextmanager
        def db():
            with closing(sqlite3.connect(tmp + '/test.sqlite')) as conn, conn:
                yield conn

        with db() as conn:
            conn.execute('CREATE TABLE scan_events(cursor INTEGER PRIMARY KEY)')
            conn.executemany('INSERT INTO scan_events VALUES(?)', [(1,), (2,), (3,)])
        app = FastAPI()
        install(app, SimpleNamespace(db=db))
        lan, remote = TestClient(app), TestClient(app)
        url = '/api/scanner/inbox'
        self.assertEqual(lan.get(url).json(), dict(read=0, clear=0))
        self.assertEqual(lan.post(url+'?field=clear&cursor=2',json={}).status_code, 200)
        self.assertEqual(remote.get(url).json(), dict(read=2, clear=2))
        self.assertEqual(remote.post(url+'?field=read&cursor=3',json={}).status_code, 200)
        self.assertEqual(lan.post(url+'?field=clear&cursor=1',json={}).status_code, 200)
        self.assertEqual(lan.post(url+'?field=clear&cursor=4',json={}).status_code, 422)
        self.assertEqual(lan.get(url).json(), dict(read=3, clear=2))
        with db() as conn:
            self.assertEqual(conn.execute('SELECT count(*) FROM scan_events').fetchone()[0], 3)


    def test_private_worker_and_compatibility_handler_share_inbox_state(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())

        @contextmanager
        def db():
            with closing(sqlite3.connect(tmp + '/test.sqlite', timeout=10)) as conn, conn:
                yield conn

        with db() as conn:
            conn.execute('CREATE TABLE scan_events(cursor INTEGER PRIMARY KEY)')
            conn.executemany('INSERT INTO scan_events VALUES(?)', [(1,), (2,), (3,)])
            conn.execute('CREATE TABLE notification_outbox(event_id TEXT, status TEXT)')
            conn.execute("INSERT INTO notification_outbox VALUES('fixture','queued')")
        app = FastAPI()
        install(app, SimpleNamespace(db=db))
        client = TestClient(app)
        url = '/api/scanner/inbox'
        dispatch = market_worker(SimpleNamespace(app=app))
        self.assertEqual(client.get('/api/v1/inbox').status_code, 404)

        async def wire(read, clear):
            payload = json.dumps(['inbox', [read, clear]]).encode()
            try:
                data = await worker_call(dispatch, payload)
            except HTTPException as exc:
                reply = worker_reply(exc, True)
            else:
                reply = worker_reply(data, False)
            return int.from_bytes(reply[:2], 'big'), json.loads(reply[2:])

        self.assertEqual(asyncio.run(wire(0, 0)), (200, dict(read=0, clear=0)))
        self.assertEqual(client.post(url+'?field=read&cursor=2').json(), dict(read=2, clear=0))
        self.assertEqual(asyncio.run(wire(1, 1)), (200, dict(read=2, clear=1)))
        with db() as conn:
            conn.execute('INSERT INTO scan_events VALUES(4)')
        # A later event cannot be cleared by an older observed cursor.
        self.assertEqual(asyncio.run(wire(3, 3)), (200, dict(read=3, clear=3)))
        self.assertEqual(client.get(url).json(), dict(read=3, clear=3))
        missing = client.post(url+'?field=clear&cursor=5')
        self.assertEqual(missing.status_code, 422)
        self.assertEqual(asyncio.run(wire(5, 5)), (422, missing.json()))
        for read, clear in [(True, 0), (1.0, 0), ('1', 0), (-1, 0),
                            (0, 1), (3, 2), (9007199254740992, 0), (2**64, 0)]:
            code, detail = asyncio.run(wire(read, clear))
            self.assertEqual((code, detail), (422, {'detail':'请求字段或格式不正确'}))

        async def concurrent():
            return await asyncio.gather(wire(2, 2), wire(4, 0), wire(1, 0))
        self.assertEqual([code for code, _ in asyncio.run(concurrent())], [200, 200, 200])
        self.assertEqual(client.get(url).json(), dict(read=4, clear=3))
        # The schema-compatible path keeps Pydantic's integer coercion.
        self.assertEqual(client.post(url+'?field=read&cursor=1.0').status_code, 200)
        self.assertEqual(client.post(url+'?field=read&cursor=0').status_code, 422)
        self.assertEqual(client.post(url+'?field=READ&cursor=1').status_code, 422)
        self.assertEqual(client.post(url+'?field=read').status_code, 422)
        self.assertEqual(client.post(url+'?cursor=1').status_code, 422)
        self.assertEqual(client.get(url).json(), dict(read=4, clear=3))

        ceiling = 9007199254740991
        with db() as conn:
            conn.execute('INSERT INTO scan_events VALUES(?)', (ceiling,))
        self.assertEqual(asyncio.run(wire(ceiling, ceiling)),
                         (200, dict(read=ceiling, clear=ceiling)))
        self.assertEqual(client.get(url).json(), dict(read=ceiling, clear=ceiling))
        with db() as conn:
            self.assertEqual(conn.execute('SELECT cursor FROM scan_events ORDER BY cursor').fetchall(),
                             [(1,), (2,), (3,), (4,), (ceiling,)])
            self.assertEqual(conn.execute('SELECT * FROM notification_outbox').fetchall(),
                             [('fixture', 'queued')])
            self.assertEqual(conn.execute('SELECT count(*) FROM scanner_inbox_state').fetchone()[0], 1)
