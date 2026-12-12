from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
import sqlite3
import tempfile
from threading import Barrier
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi.testclient import TestClient
from app import analysis_archive as archive, main


class ReportArchiveStoreTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)/'市场.sqlite'
        self.chart = SimpleNamespace(symbol='US.AAPL', period='5m', mode='all')
        self.reference = archive
        if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = spec_from_file_location('reference_archive', Path(root)/'app/analysis_archive.py')
            self.reference = module_from_spec(spec)
            spec.loader.exec_module(self.reference)
        self.old = self.reference.ReportArchive(self.connect)
        self.market = archive.ReportArchive(self.connect, lambda: self.path, True)
        self.gateway = archive.ReportArchive(self.connect, lambda: self.path)
        self.owner = 'a'*64
        self.other = 'b'*64
        for module in {self.reference, archive}:
            clock = patch.object(module, 'timestamp', return_value='2026-03-06T15:40:00.000+00:00')
            clock.start()
            self.addCleanup(clock.stop)

    @contextmanager
    def connect(self):
        with closing(sqlite3.connect(self.path,timeout=10)) as db, db:
            db.row_factory = sqlite3.Row
            yield db

    def save(self,store,owner,key):
        return store.save(owner,key,self.chart,'2026-03-06T15:39:00.000+00:00',
                          {'分析':'中文🧭','nested':[None,0,False,{'id':key}]})

    def test_v1_file_shared_by_chart_gateway_and_restarted_clients(self):
        for i in range(63):
            self.save(self.old,self.owner,'legacy-'+str(i))
            self.save(self.old,self.other,'other-'+str(i))
        for store,key in [(self.market,'chart'),(self.gateway,'gateway')]:
            report = self.save(store,self.owner,key)
            self.assertEqual(self.old.get(self.owner,key),report)
            self.assertIsNone(self.old.get(self.other,key))
        cursor = 2**63-1
        counts = []
        while cursor is not None:
            expected = self.old.page(self.owner,cursor)
            for store in [self.market,self.gateway]:
                self.assertEqual(store.page(self.owner,cursor),expected)
            counts.append(len(expected['reports']))
            cursor = expected['next']
        self.assertEqual(counts,[30,30,5])
        with patch.object(main, 'DB', str(self.path)):
            client = TestClient(main.app)
            url = '/api/market-analysis/archive'
            with patch.dict(os.environ, {'TRUSTED_USER_HEADER': ''}):
                self.assertEqual(client.get(url,headers={'X-Analysis-Archive':self.owner}).json(),self.old.page(self.owner,2**63-1))
                detail = client.get(url+'/gateway',headers={'X-Analysis-Archive':self.owner})
                self.assertEqual(detail.json(),self.old.get(self.owner,'gateway'))
                self.assertEqual(detail.headers['cache-control'],'private, no-store')
                self.assertEqual(client.get(url+'/gateway',headers={'X-Analysis-Archive':self.other}).status_code,404)

    @unittest.skipUnless(archive._native_archive is not None,'requires packaged native archive')
    def test_gateway_open_existing_and_chart_create(self):
        with self.assertRaises(sqlite3.OperationalError):
            self.gateway.page(self.owner,1)
        self.assertFalse(self.path.exists())
        self.assertEqual(self.market.page(self.owner,1),{'reports':[],'next':None})
        self.assertTrue(self.path.exists())
        self.assertEqual(self.gateway.page(self.owner,1),{'reports':[],'next':None})
        with self.connect() as db:
            self.assertEqual(db.execute('PRAGMA journal_mode').fetchone()[0],'wal')

    def test_caller_connection_retains_shared_memory_and_rollback(self):
        uri='file:analysis_archive_fixture?mode=memory&cache=shared'
        with closing(sqlite3.connect(uri,uri=True)) as keeper:
            @contextmanager
            def shared():
                with closing(sqlite3.connect(uri,uri=True)) as db, db:
                    db.row_factory=sqlite3.Row
                    yield db
            writer=archive.ReportArchive(shared,lambda:uri)
            reader=self.reference.ReportArchive(shared)
            for i in range(32):
                self.save(writer,self.owner,'memory-'+str(i))
            self.assertEqual(writer.page(self.owner,2**63-1),reader.page(self.owner,2**63-1))
            self.assertEqual(writer.page(self.owner,3),reader.page(self.owner,3))
            self.assertEqual(writer.get(self.owner,'memory-7'),reader.get(self.owner,'memory-7'))
            self.assertIsNone(writer.get(self.other,'memory-7'))
            with self.assertRaises(sqlite3.IntegrityError):
                self.save(writer,self.owner,'memory-7')
            self.assertEqual(keeper.execute('SELECT COUNT(*) FROM chart_reports').fetchone(),(32,))

    def test_clock_overrides_report_fields_without_mutating_input(self):
        payload = {'completed':'old', 'started':'old', 'value':2**81, 'name':'中文🧭'}
        expected = self.old.save(self.owner, 'original', self.chart, 'start', payload)
        actual = self.market.save(self.owner, 'new', self.chart, 'start', payload)
        self.assertEqual(actual, expected)
        self.assertEqual(self.gateway.get(self.owner, 'new'), expected)
        self.assertEqual(payload['completed'], 'old')
        self.assertEqual(payload['started'], 'old')
        with self.connect() as db:
            rows = db.execute('SELECT report FROM chart_reports ORDER BY seq').fetchall()
            self.assertEqual(rows[0][0], rows[1][0])

    def test_duplicate_writers_leave_one_complete_report(self):
        self.market.page(self.owner,1)
        ready=Barrier(4)
        def submit(i):
            ready.wait(timeout=5)
            try:
                self.save([self.market,self.gateway][i%2],self.owner,'duplicate')
            except sqlite3.IntegrityError:
                return False
            return True
        with ThreadPoolExecutor(max_workers=4) as pool:
            self.assertEqual(list(pool.map(submit,range(4))).count(True),1)
        self.assertEqual(len(self.old.page(self.owner,2**63-1)['reports']),1)
        self.assertEqual(self.old.get(self.owner,'duplicate')['nested'][-1],{'id':'duplicate'})
