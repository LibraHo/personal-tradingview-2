import asyncio
import copy
import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch
from datetime import datetime
from zoneinfo import ZoneInfo

from app.scan_service import ScanService

def plan(symbols=None):
    return {'id':'plan','version':1,'name':'queue test','periods':['1d'],'live':True,'lookback':1,
            'scope':{'kind':'symbols','market':'US','symbols':symbols or ['US.AAPL']},
            'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt',
                      'right':{'name':'NUMBER','value':10}}]}

def candles():
    return [{'time':100,'close_time':200,'confirmed':False,'open':12,'high':13,'low':11,'close':12,'volume':100}]

class ScanJobTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.directory=tempfile.TemporaryDirectory()
        self.path=Path(self.directory.name)/'market.sqlite3'
        self.service=ScanService(SimpleNamespace(connect_db=self.db), None, database_path=lambda: self.path)
        self.service.init()
        with self.db() as db:
            db.executescript('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT); CREATE TABLE symbol_names(symbol TEXT,name TEXT);')
        async def resolve(scope, **options):
            return [{'symbol':symbol,'name':symbol,'groups':[]} for symbol in scope['symbols']]
        self.service.resolve=AsyncMock(side_effect=resolve)
        self.service.load=AsyncMock(return_value=candles())

    @contextmanager
    def db(self):
        connection=sqlite3.connect(self.path,timeout=10)
        connection.row_factory=sqlite3.Row
        try:
            with connection:
                yield connection
        finally:
            connection.close()

    async def asyncTearDown(self):
        await self.service.stop()
        self.directory.cleanup()

    async def test_concurrent_plan_revisions_use_one_write_transaction(self):
        from threading import Barrier
        saved = self.service.plan(plan())
        ready = Barrier(2)
        def edit(label):
            ready.wait(timeout=5)
            return self.service.plan(dict(plan(), name=label), saved['id'])
        first, second = await asyncio.gather(*(asyncio.to_thread(edit, label) for label in ('A', 'B')))
        self.assertEqual({first['version'], second['version']}, {2, 3})
        latest = self.service.get('plans', saved['id'])
        self.assertEqual(latest, max((first, second), key=lambda p: p['version']))

    async def test_superseded_runner_cannot_remove_new_task(self):
        async def run(*args):
            return None
        replacement = asyncio.get_running_loop().create_future()
        with patch.object(self.service, 'get', return_value={}), patch.object(self.service, 'execute', run):
            self.service.queue_job('same')
            old = self.service.runners['same']
            self.service.queue_job('same')
            self.assertIs(self.service.runners['same'], old)
            self.service.runners['same'] = replacement
            await old
            self.assertIs(self.service.runners.pop('same'), replacement)
            self.assertNotIn(old, self.service.tasks)
        replacement.cancel()

    async def state(self,ident,status):
        for attempt in range(150):
            job=self.service.get('jobs',ident)
            if job['status']==status:
                return job
            await asyncio.sleep(.01)
        self.fail('Expected '+status+', got '+job['status']+' '+str(job.get('error')))

    async def test_retry_only_throttled_period(self):
        config = dict(plan(), periods=['1d', '1w'])
        self.service.load.side_effect = [candles(), ValueError('本地行情限频，请在 3 秒后再试'), candles()]
        first = await self.service.submit(config)
        job = await self.state(first['id'], 'completed')
        self.assertEqual([call.args[1] for call in self.service.load.await_args_list], ['1d', '1w', '1w'])
        self.assertEqual((job['done'], job['total'], job['failures']), (2, 2, []))

    async def test_throttle_retry_bounded_and_short_history_final(self):
        throttle = ValueError('本地行情限频，请在 3 秒后再试')
        short = ValueError('1d 指标历史不足：至少需要 25 根，当前可用 13 根；可用历史已到边界')
        self.service.load.side_effect = [throttle, short, throttle]
        first = await self.service.submit(plan(['US.AAPL', 'US.MSFT']))
        job = await self.state(first['id'], 'partial')
        self.assertEqual(self.service.load.await_count, 3)
        self.assertEqual((job['done'], job['total']), (2, 2))
        self.assertEqual({r['symbol']: r['failure_kind'] for r in job['failures']},
                         {'US.MSFT': 'insufficient_history', 'US.AAPL': 'rate_limit'})

    async def test_structure_rule_upgrade_preserves_receipts_but_rechecks_new_scans(self):
        definition=plan()
        self.service.load.return_value=[{**candles()[0],'time':100+i,'close_time':101+i,'confirmed':True} for i in range(80)]
        definition['periods']=['60m']
        definition['rules'][0]['left']={'name':'MACD','line':'底部钝化'}
        with patch.object(self.service,'timing_version',return_value=2):
            first=await self.service.submit(definition,request_id='old-structure-scan')
            await self.state(first['id'],'completed')
        self.assertFalse(self.service.plan_results(definition)['ready'])
        receipt=await self.service.submit(definition,request_id='old-structure-scan')
        self.assertEqual(receipt['id'],first['id'])
        fresh=await self.service.submit(definition)
        self.assertNotEqual(fresh['id'],first['id'])

    async def test_pause_during_calendar_lookup_survives_due_and_error_paths(self):
        saved = self.service.plan(plan())
        monitor = await self.service.create_monitor({'plan_id': saved['id']})
        for calendar_failed in (False, True):
            with self.subTest(calendar_failed=calendar_failed):
                self.service.put('monitors', {**monitor, 'enabled': True})
                async def pause_during_lookup(*args):
                    current = self.service.get('monitors', monitor['id'])
                    self.service.put('monitors', {**current, 'enabled': False, 'next_run': 0})
                    if calendar_failed:
                        raise ValueError('calendar unavailable')
                    return True, None
                self.service.monitor_due = pause_during_lookup
                with patch('app.scan_service.asyncio.sleep', side_effect=asyncio.CancelledError):
                    with self.assertRaises(asyncio.CancelledError):
                        await self.service.schedule()
                self.assertFalse(self.service.get('monitors', monitor['id'])['enabled'])
                self.assertEqual(self.service.list('jobs'), [])

    async def test_due_monitor_records_slot_and_job_in_the_submission(self):
        saved = self.service.plan(plan())
        monitor = await self.service.create_monitor({'plan_id': saved['id']})
        self.service.monitor_due = AsyncMock(return_value=(True, 123.0))
        with patch('app.scan_service.asyncio.sleep', side_effect=asyncio.CancelledError):
            with self.assertRaises(asyncio.CancelledError):
                await self.service.schedule()
        current = self.service.get('monitors', monitor['id'])
        self.assertEqual(current['last_schedule_slot'], 123.0)
        self.assertFalse(current['force_run'])
        self.assertEqual(self.service.get('jobs', current['last_job'])['monitor_id'], monitor['id'])

    async def test_legacy_intraday_job_stays_readable_but_is_not_a_fresh_result(self):
        params = {**plan(), 'periods':['5m']}
        pending = await self.service.submit(params, request_id='before-upgrade')
        job = await self.state(pending['id'], 'completed')
        old = self.service.fingerprint(params, legacy_timing=True)
        job.update(fingerprint=old, monitor_snapshot={'follow_watchlists':False})
        del job['timing_version']
        self.service.put('jobs', job)
        with self.db() as db:
            db.execute('UPDATE scan_requests SET fingerprint=? WHERE job_id=?', (old, job['id']))
        self.assertEqual(self.service.plan_results(params)['status'], 'not_started')
        receipt = await self.service.submit(params,request_id='before-upgrade')
        self.assertEqual(receipt['id'],job['id'])
        fresh = await self.service.submit(params)
        self.assertNotEqual(fresh['id'],job['id'])
        self.assertEqual((await self.state(fresh['id'],'completed'))['timing_version'],self.service.timing_version(params))

    async def test_retry_preserves_history_and_only_rechecks_failed_pairs(self):
        config = plan()
        config['periods'] = ['1d','1w']
        self.service.load.side_effect = [candles(), ValueError('missing weekly candle')]
        first = await self.service.submit(config)
        parent = await self.state(first['id'], 'partial')
        self.assertIn('missing weekly candle', parent['failures'][0]['error'])
        self.service.load.side_effect = None
        child = await self.service.retry(parent['id'], 'api')
        result = await self.state(child['id'], 'completed')
        self.assertEqual([r['period'] for r in result['results']], ['1w'])
        self.assertEqual(result['retry_of'], parent['id'])
        self.assertEqual((await self.service.retry(parent['id'], 'api'))['id'], child['id'])
        self.assertEqual(self.service.get('jobs',parent['id'])['failures'],parent['failures'])

    async def test_afternoon_120m_last_confirmed_close(self):
        from app.scan_calendar import latest_intraday_close
        now = datetime(2026,11,23,14,30,tzinfo=ZoneInfo('Asia/Shanghai'))
        latest = latest_intraday_close('SH.600000','120m',{'2026-11-23':'WHOLE'},now.timestamp())
        self.assertEqual(latest,now.replace(hour=11,minute=30).timestamp())

    async def test_audit_freezes_selected_excluded_missing_groups_and_full_parameters(self):
        workspace={'markets':{'US':{'groups':[
            {'id':'a','name':'科技组','symbols':['US.AAPL']},
            {'id':'b','name':'金融组','symbols':['US.JPM']},
            {'id':'empty','name':'空组','symbols':[]}]}}}
        with self.db() as db:
            db.execute("INSERT INTO settings VALUES('workspace',?)",(json.dumps(workspace),))
        target=plan()
        target['scope']={'kind':'groups','market':'US','groups':['US:a','US:empty','US:missing']}
        target['rules'][0]['left']={'name':'MACD','line':'macd','params':{'fast':8}}
        job=await self.service.submit(target,source='browser')
        await self.service.control(job['id'],'pause')
        audit=self.service.get('jobs',job['id'])
        snapshot=audit['scope_snapshot']
        self.assertEqual([g['name'] for g in snapshot['selected_groups']],['科技组','空组'])
        self.assertEqual([g['name'] for g in snapshot['excluded_groups']],['金融组'])
        self.assertEqual(snapshot['missing_groups'],['US:missing'])
        self.assertEqual(snapshot['empty_groups'],['US:empty'])
        self.assertEqual(snapshot['selected_groups'][0]['symbols'],['US.AAPL'])
        self.assertEqual(audit['execution_plan']['rules'][0]['left']['params'],{'fast':8,'slow':26,'signal':9})
        workspace['markets']['US']['groups'][0].update(name='后来改名',symbols=['US.MSFT'])
        with self.db() as db:
            db.execute("UPDATE settings SET value=? WHERE key='workspace'",(json.dumps(workspace),))
        self.assertEqual(self.service.get('jobs',job['id'])['scope_snapshot'],snapshot)
        listing=self.service.job_summaries()[0]
        self.assertEqual(listing['source'],'browser')
        self.assertEqual(listing['condition_count'],1)
        self.assertEqual(listing['scope_summary']['selected_groups'],['科技组','空组'])
        self.assertNotIn('execution_plan',listing)

    async def test_queued_group_scope_uses_submission_members_even_after_watchlist_changes(self):
        workspace={'markets':{'US':{'groups':[{'id':'a','name':'原分组','symbols':['US.AAPL']}]}}}
        with self.db() as db:
            db.execute("INSERT INTO settings VALUES('workspace',?)",(json.dumps(workspace),))
        target=plan();target['scope']={'kind':'all','market':'US'}
        job=await self.service.submit(target)
        await self.service.control(job['id'],'pause')
        workspace['markets']['US']['groups'][0]['symbols']=['US.MSFT']
        with self.db() as db:
            db.execute("UPDATE settings SET value=? WHERE key='workspace'",(json.dumps(workspace),))
        from app.scan_service import ScanService
        self.service.resolve=ScanService.resolve.__get__(self.service)
        await self.service.control(job['id'],'resume')
        await self.state(job['id'],'completed')
        self.assertEqual(self.service.load.call_args_list[0].args[0],'US.AAPL')

    async def test_history_backfills_legacy_jobs_and_refreshes_after_controls(self):
        legacy=plan()
        with self.db() as db:
            db.execute("INSERT INTO scan_jobs VALUES(?,?,?)",('legacy',json.dumps({'id':'legacy','status':'completed','created':10,'plan':legacy,'results':[]}),11))
        self.service.init()
        with self.db() as db:
            self.assertEqual(db.execute("SELECT count(*) FROM scan_job_history WHERE id='legacy'").fetchone()[0],1)
        job=await self.service.submit(plan())
        await self.service.control(job['id'],'pause')
        rows=self.service.job_summaries()
        self.assertEqual(rows[0]['status'],'paused')
        self.assertEqual(rows[-1]['id'],'legacy')
        self.assertEqual(rows[-1]['condition_count'],1)

    async def test_submit_returns_before_slow_scope_and_keeps_snapshot(self):
        release=asyncio.Event()
        async def slow(scope, **options):
            await release.wait()
            return [{'symbol':'US.AAPL','name':'Apple','groups':[]}]
        self.service.resolve.side_effect=slow
        original=plan()
        job=await asyncio.wait_for(self.service.submit(original),timeout=.15)
        original['rules'][0]['right']['value']=999
        self.assertEqual(job['status'],'queued')
        self.assertEqual(self.service.get('jobs',job['id'])['plan']['rules'][0]['right']['value'],10)
        release.set()
        finished=await self.state(job['id'],'completed')
        self.assertEqual(finished['done'],1)
        self.assertGreaterEqual(finished['finished'],finished['started'])

    async def test_api_scan_keeps_active_monitor_history_separate(self):
        configuration=plan()
        monitor=self.service.put('monitors',{'id':'monitor','plan':configuration,'enabled':False,
            'follow_watchlists':True,'interval_seconds':120,'activated_at':0})
        monitored=await self.service.submit(configuration,monitor)
        requested=await self.service.submit(configuration,force=True)
        self.assertNotEqual(monitored['id'],requested['id'])
        self.assertEqual(monitored['monitor_id'],monitor['id'])
        self.assertIsNone(requested.get('monitor_id'))
        self.assertFalse(requested['reused'])

    async def test_idempotency_active_reuse_and_cached_result(self):
        first=await self.service.submit(plan(),request_id='user-intent-1')
        second=await self.service.submit(plan(),request_id='user-intent-1')
        self.assertEqual(first['id'],second['id'])
        self.assertTrue(second['reused'])
        active=await self.service.submit(plan(),force=True)
        self.assertEqual(active['id'],first['id'])
        await self.state(first['id'],'completed')
        cached=await self.service.submit(plan())
        self.assertEqual(cached['id'],first['id'])
        self.assertEqual(cached['reuse_reason'],'fresh_result')
        await self.service.submit(plan(['US.MSFT']),request_id='different-intent')
        with self.assertRaises(ValueError):
            await self.service.submit(plan(['US.MSFT']),request_id='user-intent-1')
        fresh=await self.service.submit(plan(),force=True)
        self.assertNotEqual(fresh['id'],first['id'])

    async def test_api_scan_is_independent_of_scheduled_windows(self):
        configuration=plan()
        monitor=self.service.put('monitors',{'id':'monitor','plan':configuration,'enabled':False,
            'follow_watchlists':True,'interval_seconds':120,'activated_at':0})
        monitored=await self.service.submit(configuration,monitor)
        requested=await self.service.submit(configuration,force=True)
        self.assertNotEqual(monitored['id'],requested['id'])
        await self.state(monitored['id'],'cancelled')
        await self.state(requested['id'],'completed')

    async def test_deletion_cancels_active_runner_and_prevents_late_resurrection(self):
        from test_monitor_sessions import timestamp
        now=timestamp('US','2026-11-23 10:05')
        config=self.service.plan(plan())
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        entered=asyncio.Event()
        async def wait_for_bars(*args,**kwargs):
            entered.set()
            await asyncio.Event().wait()
        self.service.load.side_effect=wait_for_bars
        with patch('app.scan_service.time.time',return_value=now):
            monitor=await self.service.create_monitor({'plan_id':config['id']})
            pending=await self.service.submit(config,monitor)
            await asyncio.wait_for(entered.wait(),5)
            await self.service.delete_monitor(monitor['id'])
            job=self.service.get('jobs',pending['id'])
            self.assertEqual(job['status'],'cancelled')
            self.assertEqual(job['controls'][-1]['reason'],'monitor_deleted')
            self.service.finish_monitor(job)
            self.assertIsNone(await self.service.submit(config,monitor,schedule_update={'force_run':False}))
            self.service.put('jobs',{**job,'status':'running'})
            self.assertEqual(self.service.get('jobs',pending['id'])['status'],'cancelled')
            with self.assertRaises(KeyError):
                self.service.put('monitors',monitor)
            self.assertEqual(self.service.list('monitors'),[])

    async def test_mixed_monitor_follows_open_market_and_preserves_frozen_scope(self):
        from test_monitor_sessions import timestamp
        now=timestamp('US','2026-11-23 10:05')
        params=plan(['SH.600000','US.AAPL'])
        del params['scope']['market']
        config=self.service.plan(params)
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        self.service.load.return_value=[{**candles()[0],'time':now-60,'open_time':now-60,'close_time':now+60}]
        with patch('app.scan_service.time.time',return_value=now):
            monitor=await self.service.create_monitor({'plan_id':config['id'],'follow_watchlists':False})
            pending=await self.service.submit(config,monitor)
            job=await self.state(pending['id'],'completed')
        self.assertEqual([row['symbol'] for row in job['results']],['US.AAPL'])
        self.assertEqual(self.service.load.await_args.args,('US.AAPL','1d'))
        self.assertEqual(self.service.load.await_args.kwargs['mode'],'regular')
        self.assertEqual(self.service.load.await_args.kwargs['session_end'],timestamp('US','2026-11-23 16:00'))
        self.assertEqual(len(self.service.get('monitors',monitor['id'])['targets']),2)

    async def test_frozen_mixed_board_members_are_captured_only_while_the_market_is_open(self):
        from test_monitor_sessions import timestamp
        from unittest.mock import Mock
        params=plan()
        params['scope']={'kind':'members','symbols':['SH.BK1','US.BK2']}
        config=self.service.plan(params)
        self.service.resolve=ScanService.resolve.__get__(self.service)
        def members(board):
            code='US.AAPL' if board=='US.BK2' else 'SH.600000'
            return {'rows':[{'symbol':code,'name':code}]}
        self.service.radar=SimpleNamespace(members=Mock(side_effect=members))
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE','2026-11-24':'WHOLE'})
        monitor=await self.service.create_monitor({'plan_id':config['id'],'follow_watchlists':False})
        for market,day in [('US','2026-11-23'),('CN','2026-11-24')]:
            now=timestamp(market,day+' 10:00')
            self.service.load.return_value=[{**candles()[0],'time':now-60,'open_time':now-60,'close_time':now+60}]
            with patch('app.scan_service.time.time',return_value=now):
                current=self.service.get('monitors',monitor['id'])
                pending=await self.service.submit(config,current)
                job=await self.state(pending['id'],'completed')
            self.assertEqual(len(job['results']),1)
            self.assertEqual(job['results'][0]['market'],market)
        self.assertEqual([call.args[0] for call in self.service.radar.members.call_args_list],['US.BK2','SH.BK1'])
        self.assertEqual(len(self.service.get('monitors',monitor['id'])['targets']),2)
        self.assertFalse(self.service.plan_results(config)['result_complete'])

    async def test_pause_at_session_gate_skips_pending_provider_load(self):
        config = self.service.plan(plan())
        monitor = await self.service.create_monitor({'plan_id': config['id']})
        entered, release = asyncio.Event(), asyncio.Event()
        async def session(job, market):
            if job.get('targets'):
                entered.set()
                await release.wait()
            return True
        self.service.execution_session = session
        pending = await self.service.submit(config, monitor)
        ident = pending['id']
        runner = self.service.runners[ident]
        await asyncio.wait_for(entered.wait(), 2)
        await self.service.control(ident, 'pause')
        release.set()
        await runner
        self.assertEqual(self.service.get('jobs', ident)['status'], 'paused')
        self.service.load.assert_not_awaited()

    async def test_raw_price_scope_covers_load_and_evaluation_and_unwinds_on_error(self):
        log = []
        @contextmanager
        def raw(symbol, adjustment):
            log.append(('enter', symbol, adjustment))
            try:
                yield
            finally:
                log.append('exit')
        self.service.main.chart_prices = raw
        with patch.object(self.service, 'queue_job'):
            pending = await self.service.submit(plan())
        ident = pending['id']
        job = self.service.get('jobs', ident)
        job['execution_plan']['rules'][0]['left']['name'] = 'CHIEF_RESONANCE'
        self.service.put('jobs', job)
        async def load(*args, **kwargs):
            log.append('load')
            return candles()
        async def evaluate(*args):
            log.append('evaluate')
            raise ValueError('fixture')
        self.service.load = load
        self.service.evaluate_history = evaluate
        self.service.queue_job(ident)
        await self.service.runners[ident]
        enter = ('enter', 'US.AAPL', 'none')
        self.assertEqual(log, [enter, 'load', 'exit', enter, 'evaluate', 'exit'])
        self.assertEqual(self.service.get('jobs', ident)['failures'][0]['error'], 'fixture')

    async def test_user_pause_wins_over_late_closed_session_receipt(self):
        config = self.service.plan(plan())
        monitor = await self.service.create_monitor({'plan_id': config['id']})
        entered, release = asyncio.Event(), asyncio.Event()
        async def closed(job, market):
            entered.set()
            await release.wait()
            return None
        self.service.execution_session = closed
        pending = await self.service.submit(config, monitor)
        ident = pending['id']
        runner = self.service.runners[ident]
        await asyncio.wait_for(entered.wait(), 2)
        await self.service.control(ident, 'pause')
        release.set()
        await runner
        job = self.service.get('jobs', ident)
        self.assertEqual((job['status'], job['phase'], job['finished']), ('paused', 'paused', None))
        self.assertEqual(job['controls'][-1]['action'], 'pause')
        self.assertEqual(self.service.job_summaries()[0]['status'], 'paused')
        self.service.load.assert_not_awaited()

    async def test_suspended_monitor_resume_and_retry_never_load_after_close(self):
        from test_monitor_sessions import timestamp
        config=self.service.plan(plan())
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        monitor=await self.service.create_monitor({'plan_id':config['id']})
        with patch('app.scan_service.time.time',return_value=timestamp('US','2026-11-23 15:59')):
            with patch.object(self.service,'queue_job'):
                pending=await self.service.submit(config,monitor)
        job=self.service.get('jobs',pending['id'])
        with patch('app.scan_service.time.time',return_value=timestamp('US','2026-11-23 16:01')):
            job.update(status='interrupted',recoverable=True)
            self.service.put('jobs',job)
            await self.service.start()
            await self.state(job['id'],'cancelled')
            self.service.put('jobs',{**job,'status':'failed'})
            child=await self.service.retry(job['id'],'browser')
            await self.state(child['id'],'cancelled')
        self.service.load.assert_not_awaited()

    async def test_monitor_stops_before_next_symbol_if_a_request_outlasts_window(self):
        from test_monitor_sessions import timestamp
        now=[timestamp('US','2026-11-23 15:59:59')]
        config=self.service.plan(plan(['US.AAPL','US.MSFT']))
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        monitor=await self.service.create_monitor({'plan_id':config['id']})
        async def slow_load(*args,**kwargs):
            now[0]+=61
            return candles()
        self.service.load.side_effect=slow_load
        with patch('app.scan_service.time.time',side_effect=lambda:now[0]):
            pending=await self.service.submit(config,monitor)
            await self.state(pending['id'],'cancelled')
        self.service.load.assert_awaited_once()

    async def test_once_job_stops_before_loading_second_symbol(self):
        from test_monitor_sessions import timestamp
        now=timestamp('US','2026-11-23 10:05')
        config=self.service.plan(plan(['US.AAPL','US.MSFT']))
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        self.service.load.return_value=[{**candles()[0],'time':now-60,'open_time':now-60,'close_time':now+60}]
        with patch('app.scan_service.time.time',return_value=now):
            monitor=await self.service.create_monitor({'plan_id':config['id'],'validity':{'mode':'once'}})
            pending=await self.service.submit(config,monitor)
            job=await self.state(pending['id'],'completed')
        self.assertEqual((job['done'],job['total'],job['matched_count']),(1,2,1))
        self.assertEqual(job['stop_reason'],'once_triggered')
        self.assertFalse(self.service.plan_results(config)['result_complete'])
        self.assertEqual(self.service.get('monitors',monitor['id'])['next_run'],0)
        self.service.load.assert_awaited_once()

    async def test_queued_and_inflight_jobs_stop_at_validity_deadline(self):
        from test_monitor_sessions import timestamp
        now=[int(timestamp('US','2026-11-23 10:05'))]
        end=now[0]+60
        config=self.service.plan(plan(['US.AAPL','US.MSFT']))
        self.service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-23':'WHOLE'})
        async def slow_load(*args,**kwargs):
            self.assertEqual(kwargs['session_end'],end)
            now[0]=end
            return candles()
        self.service.load.side_effect=slow_load
        with patch('app.scan_service.time.time',side_effect=lambda:now[0]):
            monitor=await self.service.create_monitor({'plan_id':config['id'],'validity':{'mode':'until','expires_at':end}})
            with patch.object(self.service,'queue_job'):
                pending=await self.service.submit(config,monitor)
            self.service.queue_job(pending['id'],monitor)
            job=await self.state(pending['id'],'cancelled')
            self.assertIn('已到期',job['error'])
            self.assertFalse(self.service.get('monitors',monitor['id'])['enabled'])
            self.assertIsNone(await self.service.submit(config,monitor,schedule_update={'force_run':False}))
            self.service.put('jobs',{**job,'status':'queued'})
            self.service.queue_job(pending['id'],monitor)
            await self.state(pending['id'],'cancelled')
        self.service.load.assert_awaited_once()
        with self.db() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM scan_events').fetchone()[0],0)

    async def test_fifo_queue_and_paused_job_does_not_block_others(self):
        release=asyncio.Event()
        order=[]
        async def load(symbol,period,live):
            order.append(symbol)
            if symbol=='US.AAPL':
                await release.wait()
            return candles()
        self.service.load.side_effect=load
        first=await self.service.submit(plan())
        await self.state(first['id'],'running')
        second=await self.service.submit(plan(['US.MSFT']))
        paused=await self.service.control(second['id'],'pause')
        self.assertEqual(paused['status'],'paused')
        third=await self.service.submit(plan(['US.NVDA']))
        self.assertEqual(self.service.job_view(third['id'])['queue_position'],1)
        release.set()
        await self.state(third['id'],'completed')
        self.assertEqual(self.service.get('jobs',second['id'])['status'],'paused')
        await self.service.control(second['id'],'resume')
        await self.state(second['id'],'completed')
        self.assertEqual(order,['US.AAPL','US.NVDA','US.MSFT'])

    async def test_resume_during_queued_pause_drain_registers_one_replacement(self):
        async with self.service.serial:
            job = await self.service.submit(plan())
            ident = job['id']
            old = self.service.runners[ident]
            await asyncio.sleep(0)  # Old runner is waiting for the serial lock.
            await asyncio.gather(self.service.control(ident, 'pause'),
                                 self.service.control(ident, 'resume'))
            self.assertTrue(old.cancelled())
            replacement = self.service.runners[ident]
            self.assertIsNot(replacement, old)
            self.assertEqual(self.service.get('jobs', ident)['status'], 'queued')
        await replacement
        final = self.service.get('jobs', ident)
        self.assertEqual((final['status'], final['done']), ('completed', 1))
        self.assertEqual([row['action'] for row in final['controls']], ['pause', 'resume'])
        self.service.load.assert_awaited_once()

    async def test_running_pause_resume_keeps_completed_items_and_cancel(self):
        entered=asyncio.Event()
        release=asyncio.Event()
        order=[]
        async def load(symbol,period,live):
            order.append(symbol)
            if symbol=='US.MSFT' and not release.is_set():
                entered.set()
                await release.wait()
            return candles()
        self.service.load.side_effect=load
        job=await self.service.submit(plan(['US.AAPL','US.MSFT']))
        await asyncio.wait_for(entered.wait(),2)
        self.assertEqual(self.service.get('jobs',job['id'])['done'],1)
        self.assertEqual((await self.service.control(job['id'],'pause'))['status'],'pausing')
        release.set()
        await self.state(job['id'],'paused')
        await self.service.control(job['id'],'resume')
        done=await self.state(job['id'],'completed')
        self.assertEqual(done['done'],2)
        self.assertEqual(order.count('US.AAPL'),1)
        cancelled=await self.service.submit(plan(['US.TSLA']))
        self.assertEqual((await self.service.control(cancelled['id'],'cancel'))['status'],'cancelled')
        self.assertIsNotNone(self.service.get('jobs',cancelled['id'])['finished'])

    async def test_restart_recovers_the_same_jobs_and_preserves_fifo(self):
        release=asyncio.Event()
        async def blocked(symbol,period,live):
            await release.wait()
            return candles()
        self.service.load.side_effect=blocked
        first=await self.service.submit(plan())
        await self.state(first['id'],'running')
        second=await self.service.submit(plan(['US.MSFT']))
        await self.service.stop()
        self.assertEqual(self.service.get('jobs',second['id'])['status'],'queued')
        previous=self.service
        self.service=ScanService(previous.main, None, database_path=lambda: self.path)
        self.service.resolve=previous.resolve
        self.service.load=AsyncMock(return_value=candles())
        await self.service.start()
        await self.state(second['id'],'completed')
        await self.state(first['id'],'completed')
        self.assertEqual(len(self.service.list('jobs')),2)
        self.assertEqual([call.args[0] for call in self.service.load.call_args_list],['US.AAPL','US.MSFT'])

    async def test_restart_recovers_committed_progress_before_final_checkpoint(self):
        entered, release = asyncio.Event(), asyncio.Event()
        async def load(symbol, period, live):
            if symbol == 'US.AAPL':
                raise ValueError('missing')
            entered.set()
            await release.wait()
            return candles()
        self.service.load.side_effect = load
        job = await self.service.submit(plan(['US.AAPL', 'US.MSFT']))
        ident = job['id']
        runner = self.service.runners[ident]
        await asyncio.wait_for(entered.wait(), 2)
        with self.db() as db:
            base = json.loads(db.execute('SELECT payload FROM scan_jobs WHERE id=?', (ident,)).fetchone()[0])
            self.assertEqual(base['results'], [])
        self.assertEqual(self.service.job_summaries()[0]['failure_count'], 1)
        # Startup after process loss sees only the committed database.
        recovered = ScanService(self.service.main, None, database_path=lambda: self.path)
        recovered.init()
        interrupted = recovered.get('jobs', ident)
        self.assertEqual((interrupted['status'], interrupted['done']), ('interrupted', 1))
        self.assertEqual(interrupted['results'], interrupted['failures'])
        release.set()
        await runner
        recovered.load = AsyncMock(return_value=candles())
        await recovered.control(ident, 'resume')
        await recovered.runners[ident]
        final = recovered.get('jobs', ident)
        self.assertEqual((final['status'], final['done']), ('partial', 2))
        self.assertEqual([row['symbol'] for row in final['results']], ['US.AAPL', 'US.MSFT'])
        recovered.load.assert_awaited_once_with('US.MSFT', '1d', live=True)

    async def test_results_readiness_and_watchlist_change_invalidates_cache(self):
        target=plan()
        first=await self.service.submit(target)
        pending=self.service.plan_results(target)
        self.assertFalse(pending['ready'])
        self.assertEqual(pending['job_id'],first['id'])
        await self.state(first['id'],'completed')
        result=self.service.plan_results(target)
        self.assertTrue(result['ready'])
        self.assertTrue(result['fresh'])
        self.assertEqual(len(result['results']),1)
        changed=copy.deepcopy(target)
        changed['rules'][0]['right']['value']=30
        self.assertEqual(self.service.plan_results(changed)['status'],'not_started')
        summary=self.service.job_summaries()[0]
        self.assertNotIn('results',summary)
        self.assertIn('created',summary)
        self.assertIn('progress_percent',summary)

class AuditFailureTests(unittest.TestCase):
    def test_missing_indicator_names_the_condition_output_and_period(self):
        from app.scan_engine import evaluate
        configuration=plan()
        configuration['rules'][0]['left']={'name':'SMA','line':'main','params':{'period':20}}
        with self.assertRaisesRegex(ValueError,'SMA.main.*1d'):
            evaluate({'1d':candles()},configuration,'1d')

class ScheduleTests(unittest.TestCase):
    def test_daily_slots_validate_timezone_and_weekdays(self):
        from app.scan_service import validate_schedule, schedule_slot
        schedule=validate_schedule({'kind':'daily','times':['15:10','09:35'],'timezone':'Asia/Shanghai'})
        now=datetime(2026,11,19,15,11,tzinfo=ZoneInfo('Asia/Shanghai')).timestamp()
        self.assertEqual(datetime.fromtimestamp(schedule_slot(schedule,now),ZoneInfo('Asia/Shanghai')).strftime('%H:%M'),'15:10')
        self.assertGreater(schedule_slot(schedule,now,upcoming=True),now)
        for invalid in ({'kind':'daily','times':['25:00']},{'kind':'daily','times':['15:10'],'timezone':'Bad/Timezone'}):
            with self.assertRaises(ValueError):
                validate_schedule(invalid)

    def test_schedule_market_date_uses_the_selected_timezone(self):
        from app.scan_service import validate_schedule
        service=ScanService(SimpleNamespace(connect_db=None),None)
        service.calendar=SimpleNamespace(days=lambda symbol:{'2026-11-18':'WHOLE'})
        now=datetime(2026,11,19,1,0,tzinfo=ZoneInfo('Asia/Shanghai')).timestamp()
        monitor={'plan':plan(),'trading_only':True,'schedule':validate_schedule(
            {'kind':'daily','times':['01:00'],'timezone':'Asia/Shanghai','weekdays':[1,2,3,4,5]})}
        due,slot=asyncio.run(service.monitor_due(monitor,now))
        self.assertTrue(due)
        self.assertFalse(asyncio.run(service.monitor_due(monitor,now+60))[0])
        monitor['last_schedule_slot']=slot
        self.assertFalse(asyncio.run(service.monitor_due(monitor,now))[0])

if __name__=='__main__':
    unittest.main()
