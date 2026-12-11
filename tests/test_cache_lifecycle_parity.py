"""Compare upgrades, coverage and pruning to the original cache entry points on isolated databases."""
import ast
from contextlib import closing, contextmanager
from datetime import datetime, timedelta
from hashlib import sha256
import os
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi.testclient import TestClient
from app import main


class FrozenClock(datetime):
    @classmethod
    def now(cls, tz=None):
        return cls(2026, 3, 10, 2, 30, tzinfo=main.ET).astimezone(tz)


def scope_for(symbol, period):
    return 'day/stable' if period in main.LONG_PERIODS else 'hours/stable'


def reference(path):
    root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires frozen V1 cache functions')
    source = (Path(root) / 'app/main.py').read_text()
    fragments = [ast.get_source_segment(source, node) for node in ast.parse(source).body
                 if (getattr(node, 'name', '') in ('init_db', 'prune_cache', 'cache_status', 'connect_db')
                     or isinstance(node, ast.Assign) and getattr(node.targets[0], 'id', '') == 'CACHE_SCHEMA')]
    code = '\n'.join(fragments)
    digest = sha256(code.encode()).hexdigest()
    if digest != '3c6e34b72cba44275d1e2f99ab12a5066ba72571c958850f7fe4e0147cfb5da3':
        raise AssertionError('unexpected V1 cache reference '+digest)
    namespace = dict(vars(main), DB=str(path), contextmanager=contextmanager, datetime=FrozenClock,
                     scope_for=scope_for, time=SimpleNamespace(time=lambda: FrozenClock.now().timestamp()+0.5))
    exec(code, namespace)
    namespace['connect_db'] = contextmanager(namespace['connect_db'])
    return SimpleNamespace(**namespace)


def populate(db):
    now = FrozenClock.now(main.ET)
    days = {0, 1, 2, main.BROWSED_CACHE_DAYS, main.RETENTION_DAYS, main.CN_VOLUME_HISTORY_DAYS,
            main.DAILY_RETENTION_DAYS, main.LONG_RETENTION_DAYS}
    times = sorted({int((now - timedelta(days=n)).timestamp()) + offset for n in days for offset in (-1, 0, 1)})
    for scope in ['hours/stable', 'day/stable', 'adjusted/2026-03-07', 'adjusted/2026-03-08']:
        for symbol in ['US.A', 'SH.600000', 'SZ.000001']:
            for period in ['5m', '60m', '120m', '240m', '1d', '1w', '1mo', '2y']:
                for mode in ['all', 'regular']:
                    key = (scope, symbol, period, mode)
                    db.executemany('INSERT INTO bars(scope,symbol,period,mode,time) VALUES(?,?,?,?,?)',
                                   [(*key, stamp) for stamp in times])
                    db.execute('INSERT INTO cache_sync VALUES(?,?,?,?,?,?)', (*key, 365, times[-1]))
                    db.execute('INSERT INTO history_windows VALUES(?,?,?,?,?,?,?)',
                               (*key, times[0], times[1], now.timestamp()-1))
                    db.execute('INSERT INTO history_windows VALUES(?,?,?,?,?,?,?)',
                               (*key, times[2], times[-1], times[0]))
    # Older cache generations sometimes contain a missing timestamp or a text date.
    for stamp in (None, 'missing'):
        db.execute("INSERT INTO bars(scope,symbol,period,mode,time) VALUES('day/stable','US.A','1d',NULL,?)",
                   (stamp,))


def snapshot(path):
    with closing(sqlite3.connect(path)) as db:
        names = [row[0] for row in db.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
        return {name: (db.execute(f'PRAGMA table_info({name})').fetchall(),
                       db.execute(f'SELECT * FROM {name} ORDER BY rowid').fetchall()) for name in names}


class CacheLifecycleParity(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.old_path = Path(temp.name)/'old.sqlite'
        self.new_path = Path(temp.name)/'new.sqlite'
        self.old = reference(self.old_path)
        for field, value in [('DB', str(self.new_path)), ('scope_for', scope_for), ('datetime', FrozenClock),
                             ('time', SimpleNamespace(time=lambda: FrozenClock.now().timestamp()+0.5))]:
            self.enterContext(patch.object(main, field, value))

    def test_coverage_and_pruning_match_original_at_cutoffs(self):
        for app in (self.old, main):
            app.init_db()
            with app.connect_db() as db:
                populate(db)
        with closing(TestClient(main.app)) as client:
            for step in range(3):
                self.assertEqual(snapshot(self.old_path), snapshot(self.new_path))
                for symbol in (None, 'us.a', 'US.MISSING', 'SH.600000', 'SZ.000001'):
                    response = client.get('/api/cache/status', params={} if symbol is None else {'symbol': symbol})
                    self.assertEqual(response.status_code, 200)
                    self.assertEqual(response.json(), self.old.cache_status(symbol))
                self.assertEqual(client.get('/api/cache/status', params={'symbol': ''}).status_code, 400)
                if step < 2:
                    self.old.prune_cache()
                    main.prune_cache()

    def test_active_wal_only_reports_committed_bars_and_includes_journal_size(self):
        for app, path in [(self.old, self.old_path), (main, self.new_path)]:
            app.init_db()
            with app.connect_db() as db:
                db.execute("INSERT INTO bars(scope,symbol,period,mode,time) VALUES('day/stable','US.A','1d','regular',22)")
                db.commit()
                db.execute("INSERT INTO bars(scope,symbol,period,mode,time) VALUES('day/stable','US.A','1d','regular',33)")
                status = app.cache_status('US.A')
                self.assertEqual((status['total_bars'], status['series'][0]['newest']), (1, 22))
                wal_size = Path(str(path)+'-wal').stat().st_size
                self.assertGreater(wal_size, 0)
                self.assertEqual(status['bytes'], path.stat().st_size + wal_size)
            self.assertEqual(app.cache_status('US.A')['total_bars'], 2)

    def test_upgrade_conflict_and_prune_failure_are_atomic(self):
        for app in (self.old, main):
            with app.connect_db() as db:
                db.execute('CREATE TABLE bars(time INTEGER)')
                db.execute('INSERT INTO bars VALUES(44)')
                db.execute('CREATE TABLE history_windows(id INTEGER)')
                db.execute('CREATE TABLE legacy_history_windows(id INTEGER)')
            with self.assertRaises(sqlite3.OperationalError):
                app.init_db()
        self.assertEqual(snapshot(self.old_path), snapshot(self.new_path))
        for app in (self.old, main):
            with app.connect_db() as db:
                db.execute('DROP TABLE legacy_history_windows')
            app.init_db()
            app.init_db()
            with app.connect_db() as db:
                populate(db)
                db.execute("CREATE TRIGGER fail BEFORE DELETE ON cache_sync BEGIN SELECT RAISE(ABORT,'interrupted'); END")
            with self.assertRaises(sqlite3.IntegrityError):
                app.prune_cache()
        self.assertEqual(snapshot(self.old_path), snapshot(self.new_path))
        self.assertIn((44,), snapshot(self.new_path)['legacy_bars'][1])
