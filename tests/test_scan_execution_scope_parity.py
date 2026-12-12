"""Compare resumed job membership and its SQLite checkpoint through the V1/V2 worker."""
import asyncio
from dataclasses import asdict
from contextlib import closing, nullcontext
from copy import deepcopy
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from types import SimpleNamespace
from unittest import TestCase, skipUnless
from unittest.mock import patch


async def replay():
    from app import scan_service as api
    outcomes = []
    for kind in ('members', 'all', 'symbols'):
        for scenario in ('partial', 'complete', 'reactivated', 'edited', 'following', 'inactive', 'supplied', 'manual'):
            calls = []
            members = ['SH.600000', 'US.BRD']
            scope = {'kind': kind, 'symbols': members}
            plan = {'scope': scope, 'periods': ['1d', '5m'], 'rules': [], 'id': 'p'}
            monitor = dict(id='m', plan=plan, activated_at=20, follow_watchlists=False, enabled=True,
                           scope_snapshot={'prior': True}, frozen_boards={})
            job = dict(id='j', plan=plan, status='queued', market_feed='', created=5, done=2,
                       scope_snapshot={'basis': 'submission_watchlists', 'fixture': True},
                       retry_periods={'US.OLD': ['1d']},
                       results=[{'symbol': 'US.OLD', 'period': period, 'name': '旧标的', 'ignored': 5}
                                for period in ('1d','5m')])
            ready = [{'symbol': 'SH.600001', 'groups': ['main']}, {'symbol': 'US.NEW', 'name': '新标的'}]
            initial = ready if scenario == 'supplied' else None
            with closing(sqlite3.connect(':memory:')) as db:
                db.execute('CREATE TABLE scan_monitors(id TEXT, payload TEXT, updated REAL)')
                db.execute('INSERT INTO scan_monitors VALUES(?,?,0)', ('m', json.dumps(monitor)))
                db.commit()

                def read(kind, ident):
                    return json.loads(db.execute('SELECT payload FROM scan_monitors').fetchone()[0]) if kind == 'monitors' else job

                async def resolve(scope, **kwargs):
                    boards = kwargs.get('frozen_boards')
                    if boards is not None:
                        for key in (members if scenario == 'complete' else members[:1]):
                            boards[key] = deepcopy(ready)
                    live = read('monitors', 'm')
                    if scenario == 'edited':
                        live['plan'] = {**plan, 'version': 2}
                    if scenario == 'reactivated':
                        live['activated_at'] += 1
                    if scenario == 'following':
                        live['follow_watchlists'] = True
                    with db:
                        db.execute('UPDATE scan_monitors SET payload=?', (json.dumps(live),))
                    return deepcopy(ready)

                async def available(job, market):
                    calls.append(market)
                    return market == 'US' and scenario != 'inactive'

                probes = iter([False, True])
                service = SimpleNamespace(serial=asyncio.Lock(), native_database=None, db=lambda: db,
                                          get=read, put=lambda kind, job: None, feed_identity=lambda: '',
                                          timing_version=lambda plan: 1, halt_requested=lambda job: next(probes),
                                          execution_session=available, resolve=resolve, finish_monitor=lambda job: None)
                with patch.object(api, 'time', SimpleNamespace(time=lambda: 101)):
                    await api.ScanService.execute(service, job, initial, None if scenario == 'manual' else monitor)
                if scenario == 'inactive':
                    assert job['status'] == 'cancelled'
                else:
                    assert 'total' in job, job.get('error')
                payload, updated = db.execute('SELECT payload,updated FROM scan_monitors').fetchone()
                outcomes.append([kind, scenario, calls, job, json.loads(payload), updated])
    from app.monitor_sessions import SessionWindow
    for mode in ('permanent', 'once', 'until'):
        for case in ('normal', 'disabled', 'triggered', 'expired', 'old_revision', 'other_plan', 'other_version',
                     'negative_age', 'maximum_age', 'late', 'before_start', 'at_deadline', 'expired_during_io',
                     'calendar_missing', 'schedule', 'legacy_trigger', 'slot'):
            plan = dict(id='p', version=1)
            monitor = dict(enabled=case!='disabled', validity_revision=1, plan=plan, schedule=case=='schedule',
                           validity=dict(mode=mode, expires_at=100 if case=='expired' else 104))
            if case=='triggered':
                monitor['triggered_event_id']='past-event'
            job = dict(plan=dict(plan), created=90, monitor_snapshot=dict(validity_revision=1))
            if case == 'old_revision': job['monitor_snapshot'] = {}
            if case == 'other_plan': job['plan']['id'] = 'new'
            if case == 'other_version': job['plan']['version'] = 2
            if case == 'negative_age': job['created'] = 102
            if case == 'maximum_age': job['created'] = 101 - 86460
            if case == 'late': job['created'] = 101 - 86459
            if case in ('legacy_trigger', 'slot'): job['session_trigger'] = 92
            if case == 'slot': job['trigger_slot'] = 93
            calls, clock_calls = [], []
            times = iter([100, 101, {'before_start':89, 'at_deadline':110, 'expired_during_io':104}.get(case,102)])
            def clock():
                stamp = next(times)
                clock_calls.append(stamp)
                return stamp
            async def calendar(monitor, market, at, fixed, valid_at):
                calls.append([market,at,fixed,valid_at])
                if case != 'calendar_missing':
                    return SessionWindow(90, 108, 'regular', 'fixture', 110, 108)
            service = SimpleNamespace(get=lambda kind, ident: monitor, monitor_session=calendar)
            with patch.object(api, 'time', SimpleNamespace(time=clock)):
                window = await api.ScanService.execution_session(service, dict(job, monitor_id='m'), 'US')
            outcomes.append([mode, case, calls, clock_calls, asdict(window) if window else None])
    for symbol in ('US.NEW','SH.600000'):
        for case in ('manual','interval','review','extended','no_signal','declined','trigger',
                     'load_error','evaluation_error','record_error','invalid_receipt','empty'):
            timeline=[]
            plan=dict(id='p',periods=['5m','1d'],lookback=3,scope={'kind':'all'},rules=[])
            job=dict(id='j',plan=plan,status='queued',results=[],failures=[],done=0,market_feed='')
            monitor=None if case=='manual' else dict(id='m',enabled=True,validity_mode='permanent')
            session=SessionWindow(90,110,'extended' if case=='extended' else 'regular','2026-12-01',115,
                                  100 if case=='review' else None)
            async def available(job,market):
                timeline.append(('available',market))
                return session
            async def load(symbol,period,**args):
                timeline.append(('load',symbol,period,args))
                if case=='load_error' and period=='5m':raise ValueError('fixture load')
                return [dict(time=95,open_time=95,close_time=100,provider='fixture',adjustment='qfq')]
            async def evaluate(data,plan,period,monitor,symbol):
                if case=='evaluation_error':raise ValueError('fixture evaluate')
                if case=='empty': return []
                return [dict(time=95,close_time=70 if case=='no_signal' else 100,
                             confirmed=True,match=True,valid=True,checks=[])]
            def record(m,p,row,values,**args):
                timeline.append(('record',deepcopy(row),values,args))
                if case=='record_error':raise ValueError('fixture write')
                if case=='declined':return False
                if case=='trigger':return {'event':'once'}
                if case=='invalid_receipt':return 123
            svc=SimpleNamespace(serial=asyncio.Lock(),native_database=None,feed_identity=lambda:'',
                get=lambda kind,ident: monitor if kind=='monitors' else job,put=lambda kind,value:None,
                timing_version=lambda p:1,halt_requested=lambda j:False,execution_session=available,load=load,
                evaluate_history=evaluate,scan_phase=lambda *args:nullcontext(),record=record,
                save_progress=lambda j,r:timeline.append(('persist',deepcopy(r))),finish_monitor=lambda j:None)
            with patch.object(api,'time',SimpleNamespace(time=lambda:101)):
                await api.ScanService.execute(svc,job,[{'symbol':symbol,'name':'样例'}],monitor)
            assert job['status'] in ('completed','partial','cancelled'), (case,job)
            outcomes.append((symbol,case,job,timeline))
    return outcomes


REFERENCE = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')


class ScopeParity(TestCase):
    @skipUnless(REFERENCE, 'requires frozen V1')
    def test_resumption_market_filter_and_freeze(self):
        def snapshot(cwd):
            proc = subprocess.run([sys.executable, str(Path(__file__).resolve()), 'replay'], cwd=cwd, capture_output=True,
                                  text=True, check=True, env={**os.environ, 'PYTHONPATH': os.pathsep.join(filter(None,(str(cwd),os.environ.get('PYTHONPATH')))), 'PYTHONHASHSEED': '11'})
            return json.loads(proc.stdout)
        self.assertEqual(snapshot(Path(__file__).resolve().parents[1]), snapshot(REFERENCE))


if __name__ == '__main__' and sys.argv[1:] == ['replay']:
    print(json.dumps(asyncio.run(replay()), ensure_ascii=False))
