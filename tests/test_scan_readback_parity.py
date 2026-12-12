"""Replay historical checkpoint formats and signal receipts against the frozen scanner."""
from contextlib import closing
import importlib
import json
import sqlite3
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app.scan_service import ScanService
from test_order_preview_parity import legacy


class ScanReadbackParity(unittest.TestCase):
    def setUp(self):
        self.old = importlib.import_module(legacy().__package__ + '.scan_service').ScanService

    def test_checkpoint_progress_journal_and_corrupt_rows(self):
        base = {'id': '任务', 'status': 'running', 'done': 0, 'results': [], 'failures': []}
        failed = json.dumps({'status': 'failed', 'error': '读取失败', 'value': 2**70}).encode('utf-16')
        matched = '{"status":"matched","value":-0.0}'
        progress = '{"done":1,"done":2,"phase":null,"failures":[],"status":"completed"}'
        def replay(cls, checkpoint, summary, pending):
            with closing(sqlite3.connect(':memory:')) as db:
                db.executescript('CREATE TABLE scan_jobs(id,payload); CREATE TABLE scan_job_history(id,payload);'
                                 'CREATE TABLE scan_job_pending_results(job_id,position,payload);')
                db.execute('INSERT INTO scan_jobs VALUES(?,?)', ('任务', checkpoint))
                if summary is not None:
                    db.execute('INSERT INTO scan_job_history VALUES(?,?)', ('任务', summary))
                db.executemany('INSERT INTO scan_job_pending_results VALUES(?,?,?)',
                               [('任务', -index, value) for index, value in enumerate(reversed(pending))])
                try:
                    job = cls.read_job(db, '任务')
                except Exception as exc:
                    return type(exc).__name__, str(exc)
                if job.get('failures'):
                    self.assertTrue(any(job['failures'][0] is item for item in job['results']))
                return json.dumps(job, ensure_ascii=False)

        for checkpoint, summary, pending in [
            (json.dumps(base), x, rows) for x in (None, '', '{}', progress, progress.encode('utf-16'))
            for rows in ([], [failed], [matched, failed, matched])
        ] + [(json.dumps(base), 'null', []), ('[]', '{}', []), ('{', '', []),
             (json.dumps(base), '', ['{}']), (json.dumps(base), '', ['bad'])]:
            with self.subTest(checkpoint=checkpoint, summary=summary, rows=len(pending)):
                self.assertEqual(replay(self.old, checkpoint, summary, pending),
                                 replay(ScanService, checkpoint, summary, pending))

    def test_history_row_preserves_clock_order_and_payload_bytes(self):
        def replay(cls, job):
            with closing(sqlite3.connect(':memory:')) as db, patch('time.time', return_value=1234.5) as clock:
                db.execute('CREATE TABLE scan_job_history(id,created,queued,status,market,plan_id,payload)')
                cls.store_job_summary(db, job)
                return db.execute('SELECT * FROM scan_job_history').fetchone(), clock.call_count
        for key in ({}, {'updated': 8.5}, {'created': None}, {'created': 0, 'queued_at': 7}):
            job = dict(id='任务', status='paused', plan={'name': '测试', 'rules': [{}]}, failures=[{}],
                       large=2**70, value=-0.0, **key)
            self.assertEqual(replay(self.old, job), replay(ScanService, job))

    def test_receipts_after_restart_and_orphan_delivery(self):
        def replay(cls):
            with closing(sqlite3.connect(':memory:')) as db:
                service = cls(SimpleNamespace(connect_db=lambda: db), None)
                output = [service.push_audit({})]
                db.executescript('CREATE TABLE scan_run_signals(event_id,job_id,reason);'
                                 'CREATE TABLE scan_events(event_id,cursor,symbol,payload);')
                job = {'push_audit_version': 1, 'id': 'j'}
                output.append(service.push_audit(job))
                for ident in (3, 1, 2):
                    db.execute('INSERT INTO scan_run_signals VALUES(?,?,?)', (ident, 'j', None))
                    db.execute('INSERT INTO scan_events VALUES(?,?,?,?)', (ident, ident, '示例', '{}'))
                db.commit()
                output.append(service.push_audit(job))
                db.executescript('CREATE TABLE notification_channels(id,payload);'
                                 'CREATE TABLE notification_outbox(event_id,channel_id,created,status,attempts,error,updated);')
                db.execute('INSERT INTO notification_channels VALUES(?,?)', ('a', '{"name":"渠道"}'))
                db.executemany('INSERT INTO notification_outbox VALUES(?,?,?,?,?,?,?)',
                               [(1,'a',2,'failed',3,b'error',10), (1,'b',1,'sent',1,None,9)])
                db.commit()
                output.append(service.push_audit(job))
                db.execute("INSERT INTO scan_run_signals VALUES(4,'j','orphan')")
                db.execute("INSERT INTO notification_outbox VALUES(4,'a',3,'pending',0,NULL,12)")
                db.commit()
                with self.assertRaises(KeyError) as error:
                    service.push_audit(job)
                return repr(output), error.exception.args, db.in_transaction
        self.assertEqual(replay(self.old), replay(ScanService))
