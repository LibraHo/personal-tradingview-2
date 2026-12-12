import json
import sqlite3
from concurrent.futures import ThreadPoolExecutor
from threading import Barrier
import unittest
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from app import main, native_cache


@unittest.skipUnless(native_cache.save_job_progress and native_cache.read_job, 'native scan job journal disabled')
class NativeJobStoreTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / 'jobs.db'
        self.enterContext(patch.object(main, 'DB', str(self.path)))
        main.init_db()
        self.service = main.scan_service
        self.service.init()
        self.job = dict(id='replay', status='running', results=[], failures=[], done=0, matched_count=0,
                        phase='scan', phase_started_at=10., current_symbol='US.X', current_period='1d')
        self.service.put('jobs', self.job)

    def test_journal_and_summary_commit_together(self):
        first = dict(status='failed', symbol='US.X', error='缺失报价')
        self.job.update(done=1, failures=[first])
        with patch.object(native_cache, 'save_job_progress', wraps=native_cache.save_job_progress) as save:
            self.service.save_progress(self.job, first)
            save.assert_called_once()
        with patch.object(native_cache, 'read_job', wraps=native_cache.read_job) as read:
            native = self.service.get('jobs', self.job['id'])
            read.assert_called_once()
        with patch.object(native_cache, 'read_job', None):
            self.assertEqual(native, self.service.get('jobs', self.job['id']))
        self.assertEqual(native['failures'], [first])
        self.assertEqual(native['results'], [first])
        with self.assertRaises(sqlite3.IntegrityError):
            self.service.save_progress(self.job, first)
        with closing(sqlite3.connect(self.path)) as db:
            db.execute("CREATE TRIGGER reject_update BEFORE UPDATE ON scan_job_history BEGIN SELECT RAISE(ABORT,'invalid summary'); END")
        self.job['done'] = 2
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'invalid summary'):
            self.service.save_progress(self.job, dict(status='matched', symbol='US.Y'))
        self.assertEqual(self.service.get('jobs', self.job['id']), native)

    def test_late_progress_cannot_reopen_closed_journal(self):
        for native in (True, False):
            writer = native_cache.save_job_progress if native else None
            with patch.object(native_cache, 'save_job_progress', writer):
                for state in ('paused', 'interrupted', 'cancelled', 'completed', 'queued'):
                    with self.subTest(native=native, state=state):
                        job = dict(self.job, status=state, phase=state)
                        self.service.put('jobs', job)
                        late = dict(self.job, done=1, matched_count=1)
                        self.service.save_progress(late, dict(status='matched', symbol='US.X'))
                        self.assertEqual(self.service.get('jobs', 'replay'), job)
                        with self.service.db() as db:
                            self.assertEqual(db.execute(
                                'SELECT count(*) FROM scan_job_pending_results WHERE job_id=?',
                                ('replay',)).fetchone()[0], 0)

    def test_full_checkpoint_rollback_and_monitor_deletion(self):
        row = dict(status='matched', symbol='US.X')
        self.job.update(done=1, matched_count=1)
        self.service.save_progress(self.job, row)
        observed = self.service.get('jobs', 'replay')
        final = dict(observed, status='completed', phase='finished')
        with self.service.db() as db:
            db.execute("CREATE TRIGGER reject_summary BEFORE INSERT ON scan_job_history BEGIN SELECT RAISE(ABORT,'rollback'); END")
        with patch.object(native_cache, 'save_job_checkpoint', wraps=native_cache.save_job_checkpoint) as save:
            with self.assertRaisesRegex(sqlite3.IntegrityError, 'rollback'):
                self.service.put('jobs', final)
            save.assert_called_once()
        self.assertEqual(self.service.get('jobs', 'replay'), observed)
        with self.service.db() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM scan_job_pending_results').fetchone()[0], 1)
            db.execute('DROP TRIGGER reject_summary')
            db.execute("INSERT INTO scan_deleted_monitors VALUES('gone')")
        self.assertEqual(self.service.put('jobs', dict(final, monitor_id='gone')), observed)
        self.assertEqual(self.service.put('jobs', dict(final, monitor_id='gone', invalid=float('nan'))), observed)
        with self.assertRaises(KeyError):
            self.service.put('jobs', dict(final, monitor_id='gone', id='absent'))
        self.assertIs(self.service.put('jobs', final), final)
        self.assertEqual(self.service.get('jobs', 'replay'), final)
        with self.service.db() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM scan_job_pending_results').fetchone()[0], 0)

    def test_queue_and_recovery_boundaries(self):
        for ident, created, queued in [('q3', 10., 20.), ('q2', 10., None), ('q1', 10., 10.)]:
            job = dict(self.job, id=ident, status='queued', created=created)
            if queued is not None:
                job['queued_at'] = queued
            self.service.put('jobs', job)
        with patch('time.time', return_value=123.5):
            self.service.put('jobs', dict(self.job, id='interrupted', status='interrupted'))
        with self.service.db() as db:
            db.execute("UPDATE scan_job_history SET queued=0 WHERE id='q3'")
        self.assertEqual(self.service.native_queue_rows('startup'), [('q1', None), ('q2', None), ('q3', None)])
        self.assertEqual(self.service.native_queue_rows('positions'), [('q3',), ('q1',), ('q2',)])
        self.assertEqual(json.loads(self.service.native_queue_rows('recovery', 123.5)[0][0])['id'], 'interrupted')
        self.assertEqual(self.service.native_queue_rows('recovery', 124.), [])

    def test_reader_observes_one_revision_during_full_checkpoints(self):
        row = dict(status='matched', symbol='US.X')
        self.job['done'] = 1
        self.service.save_progress(self.job, row)
        start = Barrier(2)

        def checkpoint():
            start.wait()
            for i in range(50):
                with self.service.db() as db:
                    full = i % 2 == 0
                    payload = dict(self.job, results=[row] if full else [])
                    db.execute('UPDATE scan_jobs SET payload=? WHERE id=?', (json.dumps(payload), 'replay'))
                    db.execute('DELETE FROM scan_job_pending_results WHERE job_id=?', ('replay',))
                    if not full:
                        db.execute('INSERT INTO scan_job_pending_results VALUES(?,?,?)', ('replay', 1, json.dumps(row)))

        with ThreadPoolExecutor() as pool:
            writer = pool.submit(checkpoint)
            start.wait()
            for _ in range(120):
                item = self.service.get('jobs', 'replay')
                self.assertEqual(item['results'], [row])
                self.assertEqual(item['done'], 1)
            writer.result()

    def test_job_connection_reopens_when_database_link_changes(self):
        import os
        second = self.path.with_name('replacement.db')
        with closing(sqlite3.connect(self.path)) as src, closing(sqlite3.connect(second)) as dst:
            src.backup(dst)
            dst.execute("DELETE FROM scan_jobs WHERE id='replay'")
            dst.commit()
        link = self.path.with_name('live.db')
        link.symlink_to(self.path)
        session = native_cache.job_session()
        read = lambda: native_cache.read_job(link, 'replay', native_cache.database_error, session)
        try:
            self.assertIsNotNone(read())
            new = self.path.with_name('next.db')
            new.symlink_to(second)
            os.replace(new, link)
            self.assertIsNone(read())
        finally:
            session.close()
        self.assertIsNone(read())

    def test_deletion_and_legacy_payloads(self):
        self.job['monitor_id'] = 'removed'
        with self.service.db() as db:
            db.execute('INSERT INTO scan_deleted_monitors VALUES(?)', ('removed',))
            db.execute('UPDATE scan_jobs SET payload=CAST(payload AS BLOB)')
        initial = self.service.get('jobs', 'replay')
        self.service.save_progress(self.job, dict(status='matched'))
        self.service.save_progress(self.job, {'invalid': float('nan')})
        self.assertEqual(initial, self.service.get('jobs', 'replay'))
        with self.assertRaises(KeyError):
            self.service.get('jobs', 'absent')
        with self.service.db() as db:
            db.execute("INSERT INTO scan_job_pending_results VALUES('replay',1,CAST(X'80' AS TEXT))")
        with self.assertRaises(sqlite3.OperationalError) as native:
            self.service.get('jobs', 'replay')
        with patch.object(native_cache, 'read_job', None), self.assertRaises(sqlite3.OperationalError) as old:
            self.service.get('jobs', 'replay')
        self.assertEqual(str(native.exception), str(old.exception))
