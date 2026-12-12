"""Replay the durable broker worker against V1 with a local journal and fake provider."""
from contextlib import contextmanager
from datetime import date, datetime, timedelta, timezone
import importlib.util
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from app import ledger_broker
from app.broker_provider import ArchiveError, BrokerConfig


class Clock(datetime):
    @classmethod
    def now(cls, tz=None):
        fixed = cls(2026, 11, 1, 6, 30, 0, tzinfo=timezone.utc)
        return fixed.astimezone(tz) if tz else fixed.replace(tzinfo=None)


def replay(module, path):
    events = []

    @contextmanager
    def connect():
        db = sqlite3.connect(path)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()

    ids = ['大账户001', 'second:002', '大账户001']
    failing = set()

    class Broker:
        def accounts(self):
            return [dict(trd_env='SIMULATE')] + [dict(acc_id=i, trd_env='REAL') for i in ids]

        def archive_positions(self, account):
            events.append(('positions', account))
            if account in failing:
                raise ArchiveError('持仓记录无效')
            return [{'symbol': 'US.A'}]

        def archive_fills(self, account, start, end, now):
            events.append(('fills', account, start, end, now.isoformat()))
            return [start.isoformat(), end.isoformat()]

        def close(self):
            events.append('close')

    class Stop:
        def is_set(self):
            return False

        def wait(self, delay):
            events.append(('wait', delay))
            return True

    def ingest(connect_db, account, stamp, positions, fills):
        events.append(('commit', account, stamp, positions, fills))

    def capture(worker):
        with connect() as db:
            events.append((worker.status(), list(map(tuple, db.execute(
                'SELECT * FROM ledger_broker_sync ORDER BY provider'))),
                list(map(tuple, db.execute('SELECT * FROM ledger_broker_accounts ORDER BY provider,account')))))

    def queue(worker, start=None, end=None):
        try:
            events.append(worker.queue(start, end))
        except Exception as exc:
            events.append((type(exc).__name__, str(exc)))

    with patch.object(module, 'datetime', Clock), patch.object(module, 'REQUEST_GAP', 0):
        config = BrokerConfig('opend', frozenset({'archive'}), Broker)
        worker = module.Sync(connect, ingest=ingest, config=config)
        events.append(worker.status())
        queue(worker, date(2026, 2, 4), None)
        queue(worker, date(2026, 7, 4), date(2026, 11, 1))
        queue(worker, date(2026, 10, 30), date(2026, 11, 1))
        queue(worker, date(2026, 10, 30), date(2026, 11, 1))
        queue(worker, date(2026, 10, 31), date(2026, 11, 1))
        worker.once()
        capture(worker)
        with connect() as db:
            db.execute("UPDATE ledger_broker_accounts SET through='2025-12-31'")
        worker.once(Stop())
        capture(worker)
        worker = module.Sync(connect, ingest=ingest, config=config)
        failing.add(ids[0])
        worker.once()
        capture(worker)
        failing.clear()
        worker.once()
        capture(worker)
        ids[:] = [' ']
        worker.once()
        capture(worker)
        ids.clear()
        worker.once()
        capture(worker)
    return events


class ArchiveSyncParityTests(unittest.TestCase):
    def test_queue_receipt_shares_the_write_transaction(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(ledger_broker, 'datetime', Clock):
            statements = []

            @contextmanager
            def connect():
                db = sqlite3.connect(Path(folder, 'queue.db'))
                db.row_factory = sqlite3.Row
                db.set_trace_callback(statements.append)
                try:
                    with db:
                        yield db
                finally:
                    db.close()

            worker = ledger_broker.Sync(connect, config=BrokerConfig('fixture', frozenset({'archive'}), object))
            today = Clock.now(ledger_broker.ET).date()
            self.assertEqual(worker.queue(today - timedelta(days=89), today)['state'], 'queued')
            self.assertEqual(statements[-1], 'COMMIT')
            self.assertEqual(statements.count('BEGIN IMMEDIATE'), 1)
            with self.assertRaises(ledger_broker.HTTPException) as error:
                worker.queue(today - timedelta(days=90), today)
            self.assertEqual(error.exception.status_code, 422)

    def test_durable_queues_cursors_errors_and_restart(self):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen broker worker')
        spec = importlib.util.spec_from_file_location('app._prior_sync', Path(root, 'app/ledger_broker.py'))
        prior = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(prior)
        with tempfile.TemporaryDirectory() as folder:
            expected = replay(prior, Path(folder, 'old.db'))
            actual = replay(ledger_broker, Path(folder, 'new.db'))
        self.assertEqual(actual, expected)
        self.assertIn(('wait', 0), actual)
        self.assertTrue(any(isinstance(event, tuple) and event[0] == 'commit' for event in actual))
