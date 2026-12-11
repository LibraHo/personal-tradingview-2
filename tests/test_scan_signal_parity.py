"""Replay the frozen monitor against independent SQLite event and checkpoint tables."""
import ast
import hashlib
import json
import os
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_service


class SignalParity(unittest.TestCase):
    def test_transaction_and_recovery_match_v1(self):
        reference = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:
            self.skipTest('requires frozen scanner')
        source = Path(reference) / 'app/scan_service.py'
        tree = ast.parse(source.read_text())
        cls = next(node for node in tree.body if getattr(node, 'name', '') == 'ScanService')
        tree.body = [node for node in cls.body if getattr(node, 'name', '') in ('record', 'finish_monitor')]
        clock = SimpleNamespace(time=lambda: 900)
        delivery = {'fail': False}

        def enqueue(db, event, cursor):
            db.execute('INSERT INTO delivered VALUES(?,?)', (event['event_id'], cursor))
            if delivery['fail']:
                raise ValueError('offline push rollback')
            return 'offline fixture'

        env = dict(json=json, hashlib=hashlib, time=clock, dump=scan_service.dump, schedule_slot=scan_service.schedule_slot,
                   event_chart_url=scan_service.event_chart_url, queue_scan_signal=enqueue,
                   validity_status=scan_service.validity_status, stop_monitor=scan_service.stop_monitor)
        exec(compile(tree, str(source), 'exec'), env)

        def replay(record, finish, path):
            connect = lambda: sqlite3.connect(path)
            service = scan_service.ScanService(SimpleNamespace(connect_db=connect), None)
            service.init()
            plan = dict(id='p', version=7, rules=[], name='信号复核')
            monitor = dict(id='m', activated_at=10, interval_seconds=30, enabled=True,
                           name='自选', event_mode='each_bar')
            with connect() as db:
                db.execute('CREATE TABLE delivered(id TEXT PRIMARY KEY, cursor INTEGER)')
                db.execute('INSERT INTO scan_monitors VALUES(?,?,?)', ('m',json.dumps(monitor),0))

            def point(t, hit, confirmed=True):
                return dict(time=t, close_time=t+5, match=hit, valid=True, confirmed=confirmed)

            tables = ('scan_checkpoints', 'scan_events', 'scan_run_signals', 'delivered', 'scan_monitors')
            outcomes = []
            def run(points, symbol='US.AAPL', **options):
                row = dict(symbol=symbol, period='5m', session_mode='extended')
                try:
                    result = record(service, monitor, plan, row, points, **options)
                except (ValueError, sqlite3.DatabaseError) as exc:
                    result = (type(exc).__name__, str(exc))
                with connect() as db:
                    snapshot = {table: db.execute('SELECT * FROM '+table+' ORDER BY rowid').fetchall()
                                for table in tables}
                outcomes.append((result,row,snapshot))

            history = [point(5,True),point(8,False),point(20,True,False),point(20,True),point(35,True)]
            delivery['fail'] = True
            run(history, job_id='rollback')
            self.assertEqual(outcomes[-1][0], ('ValueError','offline push rollback'))
            self.assertTrue(all(not outcomes[-1][2][table] for table in tables[:-1]))
            delivery['fail'] = False
            run(history, job_id='first', interval_window=(5,50))
            self.assertEqual(len(outcomes[-1][2]['scan_events']), 4)
            run([], job_id='restart', interval_window=(70,100), coverage_start=5,
                evaluated=history+[point(44,True),point(48,True,False)])
            run([point(120,True)], job_id='gap')
            self.assertIn('信号缺口', outcomes[-1][0][1])
            monitor.update(validity={'mode':'once'}, backfill=True)
            with connect() as db:
                db.execute('UPDATE scan_monitors SET payload=?', (json.dumps(monitor),))
            run([point(i,True) for i in range(61)], symbol='SH.600000', job_id='once')
            self.assertEqual(outcomes[-1][0]['time'],11)
            run(history, symbol='US.MSFT', job_id='after-once')
            self.assertIs(outcomes[-1][0],False)
            for status in ('partial','failed','completed'):
                finish(service, {'id':'run','monitor_id':'m','status':status,'failures':[row for row in history[:2]],
                                 'error':'超过时限' if status=='failed' else None})
                with connect() as db:
                    outcomes.append(db.execute('SELECT payload FROM scan_monitors').fetchone())
            finish(service, {'id':'gone','monitor_id':'missing'})
            return outcomes

        with TemporaryDirectory() as tmp, patch.object(scan_service,'time',clock), patch.object(scan_service,'queue_scan_signal',enqueue):
            expected = replay(env['record'], env['finish_monitor'], Path(tmp)/'old.db')
            actual = replay(scan_service.ScanService.record, scan_service.ScanService.finish_monitor, Path(tmp)/'rust.db')
        self.assertEqual(actual, expected)
