"""Two independent browser clients sharing a disposable market database."""
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager, closing
from types import SimpleNamespace

from fastapi import FastAPI
from fastapi.testclient import TestClient
from app.scan_api import install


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
