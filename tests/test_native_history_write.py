import json
import os
import sqlite3
import subprocess
import sys
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Barrier
from unittest.mock import patch

from app import main as market


def bars(stamps, version):
    return [dict(time=t, open=version, high=version+1, low=0, close=version,
                 volume=None, turnover=0.5, fields={'说明': '临时', 'id': 2**59+1},
                 observed_at=100+i, provider='custom' if i % 2 else None)
            for i, t in enumerate(stamps)]


def replay(database):
    key = ('US.CACHE', '5m', 'regular')
    market.DB = database
    market.init_db()
    market.save_bars(key, bars([8, 2, 1, 3, 5, 6, 9, 7, 10, 4], 20))
    market.save_bars(key, bars([10, 9, 10], 30))
    other_key = ('US.CACHE', '5m', 'all')
    market.save_bars(other_key, bars([10], 40))
    errors = []
    with closing(sqlite3.connect(database)) as conn:
        conn.execute("""CREATE TRIGGER reject_negative BEFORE INSERT ON bars
                        WHEN NEW.low < 0 BEGIN SELECT RAISE(ABORT,'invalid low'); END""")
        conn.commit()
        bad = bars([11, 12], 50)
        bad[-1]['low'] = -2
        try:
            market.save_bars(key, bad)
        except sqlite3.IntegrityError as e:
            errors.append((e.sqlite_errorcode, e.sqlite_errorname, str(e)))
        assert len(errors) == 1
        # Failing numeric conversion or an adapted object must preserve sqlite3's semantics.
        too_large = bars([13, 14], 60)
        too_large[1]['volume'] = 2**80
        try:
            market.save_bars(key, too_large)
        except OverflowError as e:
            errors.append(str(e))
        assert len(errors) == 2

        class Price:
            def __conform__(self, protocol):
                return 71.5
        with_adapter = bars([15], 70)
        with_adapter[0]['close'] = Price()
        market.save_bars(key, with_adapter)
        rows = conn.execute('SELECT * FROM bars ORDER BY scope,symbol,period,mode,time').fetchall()
        assert len(rows) == 12 and max(row[4] for row in rows) == 15
        return rows, errors


@unittest.skipUnless(getattr(getattr(market, 'native_cache', None), 'write_local', None),
                     'native history writer disabled')
class NativeHistoryWriteTests(unittest.TestCase):
    def test_persisted_rows_errors_and_rollback(self):
        with TemporaryDirectory() as tmp:
            root = Path(__file__).resolve().parents[1]
            def run(directory, use_rust):
                code = ('import runpy,sys,json; print(json.dumps('
                        'runpy.run_path(sys.argv[1])["replay"](sys.argv[2])))')
                env = {**os.environ, 'PYTHONPATH': str(directory), 'NAS_MARKET_RUST_HISTORY_WRITE': str(use_rust)}
                # Preserve a separately installed ABI extension directory on alternative interpreters.
                env['PYTHONPATH'] += os.pathsep + os.environ.get('PYTHONPATH', '')
                stdout = subprocess.check_output([sys.executable, '-c', code, str(Path(__file__).resolve()),
                                                  str(Path(tmp) / f'{use_rust}.db')], env=env, cwd=directory)
                return json.loads(stdout)
            self.assertEqual(run(root, 1), run(os.getenv('NAS_MARKET_V1_REFERENCE', root), 0))

    def test_adapter_observations_and_invalid_metadata(self):
        key = ('US.CACHE', '5m', 'regular')
        with TemporaryDirectory() as tmp, patch.object(market, 'DB', str(Path(tmp) / 'adapter.db')):
            market.init_db()
            def adapt_text(value):
                return 'adapted' if value == 'custom' else value
            batch = bars(range(12), 2)
            with patch.dict(sqlite3.adapters):
                sqlite3.register_adapter(str, adapt_text)
                market.save_bars(key, batch)
            invalid = bars([14, 15], 3)
            invalid[1]['fields']['number'] = float('nan')
            with self.assertRaises(ValueError):
                market.save_bars(key, invalid)
            with closing(sqlite3.connect(market.DB)) as db:
                rows = db.execute('SELECT time,extra_fields,origin FROM bars ORDER BY time').fetchall()
            self.assertEqual(len(rows), 12)
            self.assertEqual([t for t, fields, _ in rows if '_observed_at' in json.loads(fields)], list(range(4, 12)))
            self.assertEqual([t for t, _, source in rows if source == 'adapted'], list(range(1, 12, 2)))
            self.assertTrue(all('_observed_at' not in bar['fields'] for bar in batch))

    def test_concurrent_batches_visible_as_whole_revisions(self):
        key = ('US.CACHE', '5m', 'regular')
        with TemporaryDirectory() as tmp, patch.object(market, 'DB', str(Path(tmp) / 'concurrent.db')):
            market.init_db()
            stamps = range(1, 37)
            market.save_bars(key, bars(stamps, 10))
            start = Barrier(3)
            def writer(starting):
                start.wait()
                for version in range(starting, starting+24):
                    market.save_bars(key, bars(stamps, version))
            def observe():
                start.wait()
                with closing(sqlite3.connect(market.DB)) as db:
                    for _ in range(120):
                        count, versions = db.execute('SELECT count(*), count(DISTINCT close) FROM bars').fetchone()
                        self.assertEqual((count, versions), (36, 1))
                        db.execute('PRAGMA wal_checkpoint(PASSIVE)').fetchone()
                    self.assertEqual(db.execute('PRAGMA integrity_check').fetchone(), ('ok',))
            # Custom binding fallback has separate coverage above. Normalized batches must use Rust.
            with patch.object(market, 'connect_db', side_effect=AssertionError('unexpected fallback')):
                with ThreadPoolExecutor(3) as pool:
                    futures = [pool.submit(writer, 100), pool.submit(writer, 200), pool.submit(observe)]
                    for future in futures:
                        future.result()
