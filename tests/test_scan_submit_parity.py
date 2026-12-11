"""Replay request claiming, history reuse, retry snapshots and scheduled scan submission."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, ExitStack
from copy import deepcopy
import importlib
import itertools
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_service
from test_scan_jobs import plan
from test_order_preview_parity import legacy


class SubmissionParity(unittest.TestCase):
    def replay(self, module, database):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(database,timeout=5)) as db:
                db.row_factory=sqlite3.Row
                with db: yield db
        host=SimpleNamespace(connect_db=connect)
        options={'database_path':lambda:database} if module is scan_service else {}
        service=module.ScanService(host,None,**options)
        service.init()
        with connect() as db:
            db.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT)')
        launched=[]
        service.queue_job=lambda ident,monitor:launched.append(ident)
        trace=[]
        ids=itertools.count()
        p=plan()
        now=[1700000000.5]
        def submit(**kw):
            try:
                value=asyncio.run(service.submit(deepcopy(p),**kw))
            except (ValueError,sqlite3.IntegrityError) as exc:
                value=[type(exc).__name__,str(exc)]
            trace.append(value)
            return value
        def state():
            with connect() as db:
                trace.append(tuple([tuple(r) for r in db.execute('SELECT * FROM '+name+' ORDER BY rowid')]
                                   for name in ['scan_jobs','scan_job_history','scan_requests','scan_monitors']))
        with ExitStack() as stack:
            stack.enter_context(patch.object(module,'uid',side_effect=lambda:'job-'+str(next(ids))))
            stack.enter_context(patch('time.time',side_effect=lambda:now[0]))
            if module is scan_service:
                native=stack.enter_context(patch.object(module.native_cache,'job_submit',wraps=module.native_cache.job_submit))
            first=submit(request_id='first')
            ident=first['id']
            submit(request_id='first')
            submit(request_id='active',force=True)
            with connect() as db:
                db.execute("UPDATE scan_requests SET fingerprint=? WHERE request_id='first'", (service.fingerprint(p,legacy_timing=True),))
            submit(request_id='first')
            p['rules'][0]['right']['value']+=1
            submit(request_id='first')
            p['rules'][0]['right']['value']-=1
            completed=service.get('jobs',ident)
            completed.update(status='completed',finished=now[0],reuse_before=now[0]+100,results=[],total=1)
            service.put('jobs',completed)
            now[0]+=10
            submit(request_id='fresh',reuse_seconds=10)
            submit(request_id='short',reuse_seconds=9)
            p['periods']=['1d','1w']
            parent={**completed,'scope_snapshot':{'basis':'prior'},'scope_summary':{'kind':'prior'},
                    'execution_plan':{'frozen':True},'targets':[{'symbol':'US.AAPL'},{'symbol':'US.T'},
                    {'symbol':'US.AAPL'}], 'retry_periods':{'US.T':['1w']},'timing_version':service.timing_version(p),
                    'results':[{'symbol':'US.AAPL','period':'1d','status':'matched'},
                               {'symbol':'US.T','period':'1w','status':'skipped'},
                               {'symbol':'US.AAPL','period':'1w','status':'failed'}]}
            submit(parent=parent)
            submit(parent=parent)
            monitor={'id':'m','enabled':True,'follow_watchlists':False}
            service.put('monitors',monitor)
            submit(monitor=deepcopy(monitor),schedule_update={'last_schedule_slot':7})
            submit(monitor=deepcopy(monitor),schedule_update={'last_schedule_slot':7})
            submit(monitor=service.get('monitors','m'),schedule_update={'last_schedule_slot':8})
            with connect() as db:
                db.execute('INSERT INTO scan_deleted_monitors VALUES(?)',('m',))
            submit(monitor=monitor,schedule_update={})
            submit(monitor=monitor)
            p['rules'][0]['right']['value']=71
            with connect() as db:
                db.execute("""CREATE TRIGGER bad_receipt BEFORE INSERT ON scan_requests WHEN NEW.request_id='broken'
                            BEGIN SELECT RAISE(ABORT,'injected receipt error'); END""")
            before=list(launched)
            submit(request_id='broken')
            self.assertEqual(before,launched)
            with connect() as db:
                self.assertIsNone(db.execute("SELECT job_id FROM scan_requests WHERE request_id='broken'").fetchone())
            state()
            with ThreadPoolExecutor(2) as pool:
                duplicate=list(pool.map(lambda _:asyncio.run(service.submit(deepcopy(p),request_id='parallel')),range(2)))
            self.assertEqual(duplicate[0]['id'],duplicate[1]['id'])
            self.assertEqual(sorted(item['reused'] for item in duplicate),[False,True])
            trace.append(launched)
            state()
            if module is scan_service:
                self.assertGreater(native.call_count,12)
        return trace

    def test_approved_jobs_and_rolled_back_claims(self):
        old=importlib.import_module(legacy().__package__+'.scan_service')
        with tempfile.TemporaryDirectory() as temp:
            expected=self.replay(old,Path(temp)/'old')
            actual=self.replay(scan_service,Path(temp)/'new')
            self.assertEqual(len(expected),len(actual))
            for i,(v1,v2) in enumerate(zip(expected,actual)):
                with self.subTest(step=i): self.assertEqual(v1,v2)
