"""Compare membership refresh transactions, TTL boundaries and ranking with the V1 directory."""
import importlib
import sqlite3
import sys
import tempfile
import threading
import types
import unittest
from contextlib import closing, contextmanager
from pathlib import Path
from unittest.mock import Mock, patch

from app import stock_search
from test_order_preview_parity import legacy


class DirectoryParity(unittest.TestCase):
    def test_refresh_rollback_and_snapshot_invalidation(self):
        old = importlib.import_module(legacy().__package__ + '.stock_search')

        def run(module, path):
            @contextmanager
            def connect():
                with closing(sqlite3.connect(path)) as db, db:
                    yield db

            with connect() as db:
                db.executescript("""
                    CREATE TABLE symbol_names(symbol TEXT PRIMARY KEY, name TEXT, updated REAL);
                    CREATE TABLE symbol_kinds(symbol TEXT PRIMARY KEY, kind TEXT);
                    CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);
                    CREATE TRIGGER reject BEFORE INSERT ON symbol_names WHEN NEW.name='reject'
                    BEGIN SELECT RAISE(ABORT,'rollback fixture'); END;
                """)
            provider = Mock()
            bridge = types.SimpleNamespace(lock=threading.Lock(), ensure=lambda: provider,
                                           rate_limit=lambda: None, refreshing_directories={'symbol_directory.SH'})
            wall = 1700000000
            clock = Mock(time=Mock(return_value=wall), monotonic=Mock(return_value=100.0))
            changes = []
            def refresh(rows, status=0):
                frame = Mock()
                frame.to_dict.return_value = rows
                provider.get_stock_basicinfo.return_value = status, frame
                try:
                    module.refresh_directory(bridge, connect, 'symbol_directory.SH')
                except Exception as error:
                    changes.append((type(error).__name__, str(error)))
                with connect() as db:
                    changes.append([db.execute('SELECT * FROM '+table+' ORDER BY 1').fetchall()
                                    for table in ('symbol_names', 'symbol_kinds', 'settings')])

            def search():
                changes.append([module.search_directory(bridge, connect, q) for q in ('600001','测试','６','５','退市')])

            with patch.object(module, 'time', clock), patch.dict(sys.modules, moomoo=types.SimpleNamespace(RET_OK=0)):
                refresh([{'code':'SH.600001','name':'  测试  '}, {'code':'SH.600001','name':'测试更新'},
                         {'code':'SH.6５６７８９','name':'全角５'}, {'code':'SH.6²3456','name':'invalid'},
                         {'code':'SH.600002','name':'退市','delisting':True}, {'code':'SZ.600009','name':'跨市场'}])
                search()
                refresh([{'code':'SH.600003','name':'first'},{'code':'SH.600004','name':'reject'}])
                refresh([{'code':'SH.600001','name':None}])
                refresh([],status=1)
                with connect() as db:
                    db.execute("UPDATE symbol_names SET name='新名称' WHERE symbol='SH.600001'")
                for age in (29.99,30.,30.01):
                    clock.monotonic.return_value = 100. + age
                    search()
                clock.time.return_value = wall + 86400
                search()
                refresh([{'code':'SH.600006','name':'测试新成员'}])
                search()
            return changes

        with tempfile.TemporaryDirectory() as temp:
            self.assertEqual(run(old,Path(temp)/'v1.db'), run(stock_search,Path(temp)/'v2.db'))
