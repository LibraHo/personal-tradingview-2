"""Run the original and native scheduler on the same monitor and queue snapshots."""
import asyncio
from contextlib import closing, contextmanager
import importlib
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_service
from test_order_preview_parity import legacy
from test_scan_jobs import plan


class SchedulerParity(unittest.TestCase):
    def tick(self, module, path):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db:
                db.row_factory = sqlite3.Row
                with db:
                    yield db

        service = module.ScanService(SimpleNamespace(connect_db=connect), None)
        service.init()
        p = plan()
        now = 1792152000.25
        rows = {
            'ready': {}, 'absent': {}, 'fixed': {'schedule': {'kind':'daily'}, 'next_run':now+60},
            'expired': {'validity':{'mode':'until','expires_at':now}},
            'disabled': {'enabled':False}, 'queued':{}, 'paused':{}, 'failed':{}, 'stale':{},
            'future': {'next_run':now+1}, 'retry': {'schedule_retry_after':now+0.5},
        }
        calls = []
        async def due(m, at):
            calls.append(('check',m['id'],at))
            if m['id'] == 'stale':
                service.put('monitors',{**m,'enabled':False})
                raise ValueError('calendar failed after edit')
            if m['id'] == 'failed':
                raise ValueError('calendar failed')
            return m['id'] != 'absent', (int(at//60)*60 if m.get('schedule') else None)
        async def submit(p, m, schedule_update):
            calls.append(('submit',m['id'],schedule_update))
        service.monitor_due, service.submit = due, submit
        with patch.object(module,'uid',return_value='schedule-failure'),patch('time.time',return_value=now):
            for ident, fields in rows.items():
                service.put('monitors',{'id':ident,'plan':p,'enabled':True,'interval_seconds':120,**fields})
            with connect() as db:
                for ident in ('paused','queued'):
                    job = {'id':'job-'+ident,'status':ident,'monitor_id':ident}
                    db.execute('INSERT INTO scan_jobs VALUES(?,?,?)',(job['id'],module.dump(job),now))
            with patch('asyncio.sleep',side_effect=asyncio.CancelledError), self.assertRaises(asyncio.CancelledError):
                asyncio.run(service.schedule())
            with connect() as db:
                stored = [[tuple(row) for row in db.execute('SELECT * FROM '+table+' ORDER BY id')]
                          for table in ('scan_monitors','scan_jobs','scan_job_history')]
            self.assertEqual(set(m[1] for m in calls if m[0]=='check'),{'ready','fixed','absent','failed','stale'})
            self.assertEqual(len(stored[2]),1)
            return calls,stored

    def test_calendar_failure_and_queue_exclusions(self):
        old = importlib.import_module(legacy().__package__+'.scan_service')
        with tempfile.TemporaryDirectory() as root:
            self.assertEqual(self.tick(old,Path(root)/'v1'),self.tick(scan_service,Path(root)/'v2'))

    def session_replay(self, module):
        from dataclasses import astuple
        from datetime import datetime
        service = module.ScanService(SimpleNamespace(connect_db=None),None)
        trace, queries = [], []
        response = None
        def calendar(symbol):
            queries.append(symbol)
            if response == 'error':
                raise OSError('exchange calendar unavailable')
            return response
        service.calendar = SimpleNamespace(days=calendar)
        async def run():
            nonlocal response
            for market, dates, zone in [('US',['2026-11-24','2026-11-27','2026-12-04'],'America/New_York'),
                                        ('CN',['2026-11-24','2026-11-27','2026-12-04'],'Asia/Shanghai')]:
                for day in dates:
                    for kind in ('error', None, 'WHOLE', 'MORNING', 'AFTERNOON'):
                        response = 'error' if kind == 'error' else {day:kind}
                        for fixed in (False,True):
                            monitor = {'enabled':True,'plan':{'scope':{'market':market}}}
                            times = ['04:00','09:30','11:30','13:00','15:00','16:00','20:00']
                            if fixed:
                                monitor['schedule'] = {'kind':'daily','timezone':zone,'weekdays':list(range(7)),'times':times}
                            if market=='US':
                                monitor['session_windows'] = {'US':[{'start':'20:00','end':'19:59'}]}
                            service.session_calendars = {}
                            for clock in times:
                                dt = datetime.fromisoformat(day+'T'+clock).replace(tzinfo=module.ZONES[market])
                                now = dt.timestamp()
                                for sec in (0,20,910):
                                    at = now + sec
                                    trace.append(service.schedule_state(monitor,at,{}))
                                    try:
                                        result = await service.monitor_session(monitor,market,now,fixed,valid_at=at)
                                        trace.append(astuple(result) if result else None)
                                    except (ValueError,OSError) as error:
                                        trace.append((type(error).__name__,str(error)))
                                    trace.append((dict(service.session_calendars),len(queries)))
        asyncio.run(run())
        return trace, queries

    def test_read_only_projection_and_worker_share_exchange_clock(self):
        old = importlib.import_module(legacy().__package__+'.scan_service')
        expected,queries = self.session_replay(old)
        actual,observed = self.session_replay(scan_service)
        self.assertEqual(queries,observed)
        self.assertEqual(len(expected),len(actual))
        for step,(left,right) in enumerate(zip(expected,actual)):
            self.assertEqual(left,right,step)
