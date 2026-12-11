from concurrent.futures import ThreadPoolExecutor
import importlib.util
import json
from pathlib import Path
import tempfile
from threading import Barrier
import unittest
from unittest.mock import patch

from app import main as market


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeSettingsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        database = patch.object(market, 'DB', str(Path(directory.name)/'settings.db'))
        database.start()
        self.addCleanup(database.stop)
        market.init_db()

    def test_concurrent_initialization_returns_one_persisted_value(self):
        from nasmarket_scan_native import setting
        barrier = Barrier(8)
        def initialize(i):
            barrier.wait(timeout=10)
            return setting(market.DB, 'theme', json.dumps('light' if i % 2 else 'dark'), True)
        with ThreadPoolExecutor(max_workers=8) as pool:
            winners = list(pool.map(initialize, range(8)))
        with market.connect_db() as db:
            saved, = db.execute("SELECT value FROM settings WHERE key='theme'").fetchone()
            self.assertEqual(db.execute('PRAGMA integrity_check').fetchone()[0], 'ok')
        self.assertEqual(winners, [saved]*8)

    def test_templates_round_trip_across_rust_and_python(self):
        from nasmarket_scan_native import setting
        template = {'公式': ['区间', None, 2**100]}
        with patch.object(market, '_native_setting', wraps=setting) as rust:
            self.assertEqual(market.put_setting('templates', market.Setting(value=template)), {'ok': True})
            rust.assert_called_once()
        with patch.object(market, '_native_setting', None):
            self.assertEqual(market.get_setting('templates')['value'], template)
            market.put_setting('templates', market.Setting(value=[template]))
        with patch.object(market, '_native_setting', setting):
            self.assertEqual(market.get_setting('templates')['value'], [template])
