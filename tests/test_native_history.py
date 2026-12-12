from contextlib import closing
import os
import sqlite3
import subprocess
import sys
import time
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from fastapi.testclient import TestClient
from app import main as market

try:
    from nasmarket_scan_native import read_history
except ImportError:
    read_history = None


@unittest.skipUnless(read_history, 'Rust SQLite reader required')
class NativeHistoryTests(unittest.TestCase):
    def test_concurrent_python_writers_rust_readers_and_wal_checkpoints(self):
        # A driver linked to a separate SQLite can crash the interpreter on a
        # concurrently truncated WAL mapping. Exercise that boundary in a child.
        with TemporaryDirectory() as tmp:
            subprocess.run([sys.executable, '-c', 'import runpy,sys; runpy.run_path(sys.argv[1])["stress_wal"](sys.argv[2])',
                            str(Path(__file__).resolve()), str(Path(tmp) / 'stress.db')], check=True, timeout=60, cwd=Path(__file__).resolve().parents[1])

    def test_scoped_windows_legacy_columns_and_snapshot(self):
        key = ('US.CACHE', '5m', 'regular')
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / 'history.sqlite3'
            with self.assertRaises(OSError):
                read_history(path, 'old', key, 0, 3)
            self.assertFalse(path.exists())
            with sqlite3.connect(path) as writer:
                writer.execute('PRAGMA journal_mode=WAL')
                writer.execute('CREATE TABLE bars(scope,symbol,period,mode,time INTEGER,price REAL,extra)')
                data = [('old', *key, i, 1.25, v) for i, v in enumerate([None, b'\x00', '中文', 2**60])]
                writer.executemany('INSERT INTO bars VALUES(?,?,?,?,?,?,?)',
                                   [*data, ('new', *key, 3, 5, None)])
                writer.commit()
                writer.execute('UPDATE bars SET price=8 WHERE time=3')
                for args, indices in [((0, 2), [2, 3]), ((0, 2, 3), [1, 2]),
                                      ((1, None, None, 2), [1, 2]), ((4, 3), []), ((0, 0), [])]:
                    result = read_history(path, 'old', key, *args)
                    self.assertEqual([tuple(r.values()) for r in result], [data[i] for i in indices])
                writer.commit()
                self.assertEqual(read_history(path, 'old', key, 0, 1)[0]['price'], 8)

    def test_job_history_session_reads_current_file_and_committed_schema(self):
        from nasmarket_scan_native import ScanJobSession, job_control_state
        key = ('US.TEST', '1d', 'regular')
        with TemporaryDirectory() as directory:
            root = Path(directory)
            link = root / 'history.db'
            link.symlink_to(root / 'first.db')
            session = ScanJobSession()
            self.addCleanup(session.close)
            def read(limit=1):
                return read_history(link, 'feed', key, 0, limit, session=session)
            with self.assertRaises(OSError):
                read()
            self.assertFalse(link.exists())
            for name, stamp in [('first.db', 100), ('second.db', 200)]:
                with closing(sqlite3.connect(root / name)) as db:
                    db.executescript('CREATE TABLE bars(scope,symbol,period,mode,time);'
                                     'CREATE TABLE scan_job_history(id,status,payload);')
                    db.execute('INSERT INTO bars VALUES(?,?,?,?,?)', ('feed', *key, stamp))
                    db.commit()
            # The runner's first journal operation opens its reusable connection.
            job_control_state(link, 'job', market.native_cache.database_error, session)
            self.assertEqual(read()[0]['time'], 100)
            with closing(sqlite3.connect(link)) as writer:
                writer.execute('UPDATE bars SET time=101')
                self.assertEqual(read()[0]['time'], 100)
                writer.commit()
                self.assertEqual(read()[0]['time'], 101)
                writer.execute('ALTER TABLE bars ADD COLUMN extra BLOB')
                writer.execute('UPDATE bars SET extra=?', (bytes([255]),))
                writer.commit()
                self.assertEqual(read()[0]['extra'], bytes([255]))
                self.assertEqual(read(0), [])
                self.assertEqual(writer.execute('PRAGMA wal_checkpoint(TRUNCATE)').fetchone(), (0, 0, 0))
            replacement = root / 'next.db'
            replacement.symlink_to(root / 'second.db')
            os.replace(replacement, link)
            self.assertEqual(read()[0]['time'], 200)
            self.assertNotIn('extra', read()[0])
            session.close()
            self.assertEqual(read()[0]['time'], 200)

    def test_public_window_includes_both_ends_and_preserves_fields(self):
        key = ('US.TEST', '5m', 'regular')
        start = int(time.time()) - 3600
        with TemporaryDirectory() as tmp, patch.object(market, 'DB', str(Path(tmp) / 'market.db')):
            market.init_db()
            bars = [dict(time=start+i*300, open=10., high=12., low=8., close=9., volume=None,
                         turnover=1., fields={'quality':'estimated'}) for i in range(4)]
            market.save_bars(key, bars)
            market.remember_history_window(key, start, start+900)
            client = TestClient(market.app)
            query = dict(zip(('symbol','period','mode'),key),start=start+300,end=start+600)
            try:
                with patch.object(market.native_cache, 'read_local', None):
                    reference = client.get('/api/bars/window', params=query).raise_for_status().json()
                with patch.object(market.native_cache, 'read_local', wraps=read_history) as native, \
                     patch.object(market.native_cache, 'adapted_history_rows', side_effect=AssertionError('unexpected fallback')):
                    result = client.get('/api/bars/window', params=query).raise_for_status().json()
                    native.assert_called_once()
                self.assertEqual(result, reference)
                self.assertEqual([b['time'] for b in result['bars']], [start+300,start+600])
                self.assertEqual(result['bars'][0]['fields'], {'quality':'estimated'})
            finally:
                client.close()

def stress_wal(path):
    from concurrent.futures import ThreadPoolExecutor
    from contextlib import closing
    from threading import Barrier

    key = ('US.CACHE', '5m', 'regular')
    with closing(sqlite3.connect(path)) as db:
        db.execute('PRAGMA journal_mode=WAL')
        db.execute('CREATE TABLE bars(scope,symbol,period,mode,time INTEGER PRIMARY KEY, version INTEGER)')
        db.executemany('INSERT INTO bars VALUES(?,?,?,?,?,0)', [('old', *key, i) for i in range(64)])
        db.commit()
    start = Barrier(5)

    def writer():
        start.wait()
        for i in range(80):
            with closing(sqlite3.connect(path,timeout=10)) as db:
                db.execute('UPDATE bars SET version=version+1')
                db.commit()
                if i%4==0:
                    db.execute('PRAGMA wal_checkpoint(PASSIVE)').fetchone()

    def reader():
        start.wait()
        for _ in range(240):
            result = read_history(path, 'old', key, 0, 64)
            assert [r['time'] for r in result] == list(range(64))
            assert len({r['version'] for r in result}) == 1

    with ThreadPoolExecutor(max_workers=5) as pool:
        futures=[pool.submit(writer) for _ in range(2)]+[pool.submit(reader) for _ in range(3)]
        for future in futures:
            future.result()
    with closing(sqlite3.connect(path)) as db:
        assert db.execute('PRAGMA integrity_check').fetchone()==('ok',)
        assert db.execute('SELECT DISTINCT version FROM bars').fetchall()==[(160,)]
