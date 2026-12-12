"""Replay cache aging, a competing refresh, and per-exchange failures without OpenD."""
import importlib
import sqlite3
import sys
import tempfile
import unittest
from contextlib import closing, contextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from app import opend_market
from test_order_preview_parity import legacy


class SecurityNamesParity(unittest.TestCase):
    def test_cached_names_and_per_exchange_refresh(self):
        old = importlib.import_module(legacy().__package__ + '.opend_market')

        def run(module, path):
            wall = 1700000000
            trace = []

            @contextmanager
            def connect():
                with closing(sqlite3.connect(path)) as db, db:
                    db.row_factory = sqlite3.Row
                    yield db

            with connect() as db:
                db.executescript("""
                    CREATE TABLE symbol_names(symbol TEXT PRIMARY KEY, name TEXT, updated REAL);
                    CREATE TRIGGER reject BEFORE INSERT ON symbol_names WHEN NEW.name='reject'
                    BEGIN SELECT RAISE(ABORT,'fixture'); END;
                """)
                db.executemany('INSERT INTO symbol_names VALUES(?,?,?)', [
                    ('US.FRESH', 'fresh', wall - 86400), ('US.RACE','old', wall - 86401),
                    ('SH.600000', 'stale', wall - 86401)])
            responses = {}
            def basicinfo(*, market, code_list):
                trace.append(('read', market, list(code_list)))
                status, records = responses[market]
                return status, SimpleNamespace(to_dict=lambda mode: records)
            @contextmanager
            def lock():
                trace.append('lock')
                with connect() as db:
                    db.execute('UPDATE symbol_names SET name=?,updated=? WHERE symbol=?',
                               ('refreshed elsewhere', wall, 'US.RACE'))
                yield
                trace.append('unlock')

            market = module.OpenDMarket(connect, {})
            market.ensure = lambda: SimpleNamespace(get_stock_basicinfo=basicinfo)
            market.rate_limit = lambda: trace.append('rate')
            market.last_activity = 12
            codes = ['US.MISS', 'SH.600000', 'US.RACE', 'SZ.000001', 'US.FRESH', 'US.MISS']
            with patch.object(module, 'time', Mock(time=lambda:wall, monotonic=lambda:30)), \
                    patch.dict(sys.modules, moomoo=SimpleNamespace(RET_OK=0)):
                trace.append(market.cached_names([]))
                trace.append(market.cached_names(codes))
                trace.append(market.names(['US.FRESH']))
                for status, rows in [(1, []), (0, [{'code':'SH.X','name':'rollback'}, {'code':'SH.X','name':'reject'}]),
                                     (0, [{'code':'SH.600000', 'name':0}, {'code':'SH.600000','name':12}])]:
                    responses.update(SH=(status, rows), SZ=(0,[{'name':'bad vendor row'}]),
                                     US=(0,[{'code':'US.EXTRA', 'name':'extra'}, {'code':'US.MISS','name':'new'}]))
                    market.lock = lock()
                    trace.append(market.names(codes))
                    trace.append(market.last_activity)
                    with connect() as db:
                        trace.append([tuple(row) for row in db.execute('SELECT * FROM symbol_names ORDER BY symbol')])
            return trace

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            expected = run(old, root/'v1')
            self.assertEqual(run(opend_market, root/'v2'), expected)
            self.assertIn(('read','US',['US.MISS','US.MISS']), expected)
            self.assertIn(('read','SH',['SH.600000']), expected)
