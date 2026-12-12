"""Durable scan jobs, versioned plans, monitoring and incremental signal events."""
import sys
import asyncio
import json
import sqlite3
from . import monitor_sessions, native_cache
import time
import uuid
from dataclasses import replace
from contextlib import contextmanager, nullcontext
from contextvars import ContextVar
from .entry_urls import event_chart_url
from .monitor_validity import normalize_validity, validity_status, stop_monitor
from .notifications import ROUTES_SCHEMA, set_monitor_routes, queue_scan_signal
from nasmarket_scan_native import (
    scan_execution_window, scan_execution_deadline, scan_job_summary_row, scan_hydrate_job, scan_push_audit,
    scan_visible_job, scan_runner, scan_control, scan_halt, scan_read_job, scan_get_record,
    scan_list_records, scan_monitor_deleted, scan_store_summary, scan_put_record, scan_progress, scan_write_progress,
    ScanExecution, ScanSubmission, scan_job_fingerprint, scan_retry_request, scan_job_summaries, scan_plan_results,
    scan_market_sources, ScanLoadPlan, ScanHistoryEvaluation, validate_schedule, scan_monitor_flags, scan_monitor_edit,
    scan_monitor_delete, scan_monitor_create, scan_monitor_record,
)
from .scan_engine import validate_plan, evaluate, HistoryShortage
from .scan_history import ScanBars
from .stock_watch_signals import STRUCTURE_LINES
from .scan_calendar import TradingCalendar
from .radar import SYMBOL, BOARD, save_labels, select_feed
from .monitor_sessions import ZONES, active_session, fixed_now, market_of, scope_markets, validate_windows
from nasmarket_scan_native import scan_record_signals, scan_finish_monitor, ScanScope, scan_watchlists, scan_timing_version
from .ledger import storage_path
from .scan_audit import execution_plan, scope_snapshot


from nasmarket_scan_native import monitor_os_slot, scan_init, scan_restart, ScanSessionGate, scan_schedule_state, ScanScheduleTick, ScanBatch as _native_batch, scan_job_start, scan_job_save_row, scan_job_settle, scan_job_abort


def dump(value): return json.dumps(value, ensure_ascii=False, allow_nan=False)
def uid(): return uuid.uuid4().hex


TERMINAL_STATUSES = ('completed', 'partial', 'cancelled', 'failed', 'interrupted')


class JobConflict(ValueError):
    pass


def schedule_slot(schedule, now, upcoming=False):
    if monitor_sessions._native_slot is not None and type(schedule) is dict:
        slot = monitor_sessions._native_slot(schedule, now, upcoming)
        if slot is not None:
            return slot[0]
    return monitor_os_slot(schedule, now, upcoming)


class ScanService:
    def __init__(self, main, radar, database_path=None):
        self.main, self.db, self.radar = main, main.connect_db, radar
        self.database_path = database_path
        self.job_connection = ContextVar('scan_job_connection', default=None)
        self.calendar = TradingCalendar(radar)
        self.tasks = set()
        self.worker = None
        self.serial = asyncio.Lock()
        self.runners = {}
        self.session_calendars = {}

    def init(self):
        scan_init(self, ROUTES_SCHEMA, time.time)

    @staticmethod
    def job_summary_row(job):
        return scan_job_summary_row(job, time.time, dump)

    @staticmethod
    def store_job_summary(db, job):
        scan_store_summary(db, job, time.time, dump)

    def list(self, kind):
        with self.db() as db:
            return scan_list_records(db, kind)

    read_job = staticmethod(scan_read_job)
    monitor_deleted = staticmethod(scan_monitor_deleted)
    hydrate_job = staticmethod(scan_hydrate_job)

    @property
    def native_database(self):
        if self.database_path is not None and self.db == self.main.connect_db and (str, sqlite3.PrepareProtocol) not in sqlite3.adapters:
            return self.database_path()
        return None

    def native_queue_rows(self, query, cutoff=None):
        path = self.native_database if native_cache.job_queue_rows is not None else None
        if path is not None:
            try:
                return native_cache.job_queue_rows(path, query, native_cache.database_error, cutoff, self.job_connection.get())
            except sqlite3.DatabaseError:
                pass  # Preserve sqlite3 decoding and exception details on damaged databases.
        return None

    def get(self, kind, ident):
        path = self.native_database if kind == 'jobs' and native_cache.read_job is not None else None
        if path is not None and type(ident) is str:
            try:
                checkpoint = native_cache.read_job(path, ident, native_cache.database_error, self.job_connection.get())
            except sqlite3.DatabaseError:
                pass  # sqlite3 reports the original decoding error for damaged legacy text.
            else:
                if checkpoint is None:
                    raise KeyError(ident)
                return self.hydrate_job(*checkpoint)
        with self.db() as db:
            return scan_get_record(db, kind, ident)

    def put(self, kind, value):
        value['updated']=time.time()
        if kind == 'jobs' and native_cache.save_job_checkpoint is not None:
            path = self.native_database
            monitor = value.get('monitor_id') or None
            if (path is not None and type(value.get('id')) is str and (monitor is None or type(monitor) is str)
                    and not any((t, sqlite3.PrepareProtocol) in sqlite3.adapters for t in (int, float, bytes, type(None)))):
                try:
                    job = dump(value)
                    row = self.job_summary_row(value)
                except (KeyError, AttributeError, TypeError, ValueError, OverflowError, RecursionError):
                    # V1 checks deletion before inspecting the contents of a late write.
                    pass
                else:
                    result = native_cache.save_job_checkpoint(path, value['id'], monitor, job, value['updated'],
                                                              row, native_cache.database_error, self.job_connection.get())
                    if result is True:
                        return value
                    if result is None:
                        raise KeyError(value['id'])
                    if result is not NotImplemented:
                        return self.hydrate_job(*result)
        with self.db() as db:
            return scan_put_record(db, kind, value, time.time, dump)

    def save_progress(self, job, result=None):
        progress = scan_progress(job, time.time)
        path = self.native_database if native_cache.save_job_progress is not None else None
        monitor = job.get('monitor_id') or None
        if (path is not None and type(job['id']) is str and (monitor is None or type(monitor) is str)
                and type(job['done']) is int and -(2**63) <= job['done'] < 2**63
                and (int, sqlite3.PrepareProtocol) not in sqlite3.adapters):
            try:
                journal_row = (job['done'], dump(result)) if result is not None else None
                summary = dump(progress)
            except (TypeError, ValueError, OverflowError):
                # Deleting a monitor takes precedence over serializing its last result.
                pass
            else:
                native_cache.save_job_progress(path, job['id'], monitor, summary, journal_row,
                                               native_cache.database_error, self.job_connection.get())
                return
        with self.db() as db:
            scan_write_progress(db, job, result, progress, dump)

    @contextmanager
    def scan_phase(self, job, phase, symbol, period):
        job.update(phase=phase, current_symbol=symbol, current_period=period, phase_started_at=time.time())
        # Publish a slow operation while it is in flight. Fast operations already
        # publish progress when the result is committed.
        timer = asyncio.get_running_loop().call_later(0.25, self.save_progress, job)
        try:
            yield
        finally:
            timer.cancel()

    def plan(self, p, ident=None):
        validate_plan(p)
        version=self.get('plans',ident)['version']+1 if ident else 1
        return self.put('plans',{**p,'id':ident or uid(),'version':version})

    def watchlists(self, market=None):
        if market is not None and market not in ("US","CN"):raise ValueError("市场须为 US 或 CN")
        feed = getattr(self.main, 'market_data', None)
        with self.db() as db:
            return scan_watchlists(db, market, feed, select_feed)

    async def resolve(self, scope, cached_names_only=False, snapshot=None, market_available=None, frozen_boards=None):
        watch = self.watchlists(scope.get('market'))
        targets = ScanScope(scope, watch, snapshot, SYMBOL)
        for board in targets.boards:
            if targets.restore(board, frozen_boards):
                continue
            if market_available and not await market_available(market_of(board)):
                continue
            members = await asyncio.to_thread(self.radar.members, board)
            targets.received(board, members, frozen_boards)
        targets.check(bool(market_available))
        if cached_names_only:
            return targets.rows()
        feed = getattr(self.main, 'market_data', None)
        for market, batches in targets.missing():
            reader = select_feed(feed, market, 'names')
            provider = reader.provider if reader else getattr(self.main, 'bridge', None)
            names_reader = getattr(provider, 'names', None)
            if names_reader:
                for batch in batches:
                    received = await asyncio.to_thread(names_reader, batch)
                    names = targets.labels(batch, received)
                    if reader and provider.source_id != 'opend':
                        await asyncio.to_thread(save_labels, self.db, provider.source_id, 'names', names)
        return targets.rows()

    def launch(self,coro):
        t=asyncio.create_task(coro); self.tasks.add(t); t.add_done_callback(self.tasks.discard)
        return t

    def feed_identity(self):
        feed = getattr(self.main, 'market_data', None)
        if feed is None:
            return ''
        return feed.identity if hasattr(feed, 'identity') else f'{feed.provider.source_id}/{feed.adjustment}'

    def market_sources(self, market=None, raw_prices=False):
        return scan_market_sources(getattr(self.main, 'market_data', None), market, raw_prices, select_feed)

    @staticmethod
    def timing_version(plan):
        return scan_timing_version(plan, STRUCTURE_LINES)

    def fingerprint(self, plan, *, legacy_timing=False, version=None):
        return scan_job_fingerprint(self, plan, legacy_timing, version, dump)

    def job_view(self, job, reused=False, reuse_reason=None, queue_positions=None):
        return scan_visible_job(self, job, reused, reuse_reason, queue_positions, time.time)

    def push_audit(self, job):
        return scan_push_audit(job, self.db)

    def job_summaries(self, market='', plan_id='', status='', limit=100, cursor=None, include_mixed=False, monitor_id=''):
        return scan_job_summaries(self, (market, plan_id, status, monitor_id), limit, cursor, include_mixed)

    def plan_results(self, plan, max_age_seconds=86400):
        return scan_plan_results(self, plan, max_age_seconds, time.time)

    def queue_job(self, ident, monitor=None):
        task = scan_runner(self, ident, monitor)
        if task is None:
            return
        def finished(completed):
            if self.runners.get(ident) is completed:
                self.runners.pop(ident, None)
        task.add_done_callback(finished)

    async def retry(self, ident, source):
        parent, monitor = scan_retry_request(self, ident, sys.modules[__name__])
        return await self.submit(parent['plan'], monitor=monitor, source=source, force=True, parent=parent)

    async def submit(self, p, monitor=None, request_id=None, force=False, reuse_seconds=86400, source='api', parent=None,
                     *, schedule_update=None):
        submission = ScanSubmission(self, p, monitor, request_id, force, reuse_seconds, source, parent,
                                    schedule_update, sys.modules[__name__])
        with self.db() as db:
            path = storage_path(db, self.native_database) if native_cache.job_submit is not None else None
            if (path is not None and submission.file_compatible()
                    and not any((t, sqlite3.PrepareProtocol) in sqlite3.adapters for t in (bytes, type(None)))):
                timeout = db.execute('PRAGMA busy_timeout').fetchone()[0]
                result = native_cache.job_submit(path, timeout, submission, native_cache.database_error)
            else:
                result = submission.claim(db)
        return submission.finish(result)

    async def control(self, ident, action):
        value, task = scan_control(self, ident, action, time.time, JobConflict)
        if task is not None:
            await asyncio.gather(task, return_exceptions=True)
        return self.job_view(value)

    def halt_requested(self, job):
        ident = job['id']
        path = self.native_database if native_cache.job_control_state is not None and type(ident) is str else None
        row = NotImplemented
        if path is not None:
            try:
                row = native_cache.job_control_state(path, ident, native_cache.database_error, self.job_connection.get())
            except sqlite3.DatabaseError:
                pass
        return scan_halt(self, job, row, time.time)

    async def load(self, symbol, period, live=False, mode='regular', session_end=None, review_close=None):
        plan = ScanLoadPlan(self.main, symbol, period, live, mode, session_end, select_feed, time.time)
        pending = plan.status_request(asyncio.to_thread)
        if pending is not None:
            plan.check_status(await pending)
        days = await asyncio.to_thread(self.calendar.days, symbol)
        window = plan.calendar(days, ScanBars, time.time)
        rows = window.rows

        async def sync_state():
            pending = window.sync_request(asyncio.to_thread)
            return (0, 0, None) if pending is None else await pending

        known, success, latest = await sync_state()
        tail = window.cache(latest)
        cached = window.read(tail, known, latest, asyncio.to_thread)
        if cached is not None:
            await rows.merge(await cached)
        coverage = window.coverage()
        if window.reusable(tail, coverage, success, True):
            return rows

        for attempt in range(2):
            rows.check()
            try:
                payload = await window.fetch(tail, attempt)
                window.check_tail(payload)
            except Exception:
                if attempt:
                    raise
                await asyncio.sleep(3.2)
                continue
            await rows.merge(payload['bars'])
            window.advance()
            _, success, _ = await sync_state()
            if window.reusable(tail, coverage, success, False):
                return rows
        window.exhausted(tail)

    async def evaluate_history(self,data,plan,period,monitor,symbol):
        request = ScanHistoryEvaluation(self, sys.modules[__name__], data, plan, period, monitor, symbol)
        while True:
            while refresh := request.refresh():
                key, pending = refresh
                data[key] = await pending
            try:
                result = await request.evaluate()
                if request.current():
                    return result
            except HistoryShortage as shortage:
                page = request.older(shortage)
                if page is None or not await page:
                    raise ValueError(f'{shortage}；可用历史已到边界') from shortage

    async def execution_session(self, job, market):
        monitor = self.get('monitors', job['monitor_id'])
        window = scan_execution_window(monitor, job, time.time)
        if window is None:
            return None
        trigger, fixed, now = window
        session = await self.monitor_session(monitor, market, trigger, fixed, valid_at=now)
        return scan_execution_deadline(monitor, session, time.time, replace)

    async def execute(self, j, targets, monitor):
        token = None
        try:
            async with self.serial:
                if native_cache.job_session is not None and self.native_database is not None:
                    token = self.job_connection.set(native_cache.job_session())
                if self.halt_requested(j):
                    return
                j = scan_job_start(self, j['id'], time.time)
                run = ScanExecution(j, monitor, targets, ZONES)
                p, raw_prices = run.plan, run.raw_prices
                async def available(market):
                    return await self.execution_session(j,market)
                eligible_markets = set()
                if monitor:
                    for market in run.candidates:
                        if await available(market):
                            eligible_markets.add(market)
                if not run.eligible(self, eligible_markets, time.time, validity_status):
                    return
                pending = run.resolution(self, available)
                resolved = await pending if pending is not None else None
                targets, batch = run.ready(self, resolved, eligible_markets, sys.modules[__name__])
                if self.halt_requested(j):
                    return
                self.put('jobs', j)
                triggered = None
                for target in targets:
                    if triggered:
                        break
                    symbol = target['symbol']
                    remaining, needed = batch.work(symbol)
                    if not remaining:
                        continue
                    data, errors = {}, {}
                    for period in needed:
                        current_session = await available(market_of(symbol)) if monitor else None
                        if monitor and not current_session:
                            break
                        options = run.load_options(current_session, period)
                        try:
                            with self.scan_phase(j, 'loading', symbol, period):
                                with self.main.chart_prices(symbol, 'none') if raw_prices else nullcontext():
                                    data[period] = await self.load(symbol, period, live=p.get('live', True), **options)
                        except Exception as error:
                            errors[period] = str(getattr(error, 'detail', error))
                        if self.halt_requested(j):
                            return
                    for period in remaining:
                        current_session = await available(market_of(symbol)) if monitor else None
                        if monitor and not current_session:
                            break
                        row = run.row(target, symbol, period, current_session)
                        try:
                            batch.check_inputs(period, errors)
                            with self.scan_phase(j, 'evaluating', symbol, period):
                                with self.main.chart_prices(symbol, 'none') if raw_prices else nullcontext():
                                    values = await self.evaluate_history(data,p,period,monitor,symbol)
                            if self.halt_requested(j):
                                return
                            if monitor and not await available(market_of(symbol)):
                                break
                            recorded, receipt = run.receipt(batch, self, row, data, values, current_session, time.time)
                            if recorded:
                                triggered = receipt
                                if triggered is False:
                                    break
                                if triggered:
                                    row.update(triggered, status='matched')
                        except Exception as error:
                            if self.halt_requested(j):
                                return
                            row.update(status='failed', error=str(error), detected_at=time.time())
                            j['failures'].append(row)
                        if scan_job_save_row(self, j, row, triggered):
                            break
                if self.halt_requested(j):
                    return
                scan_job_settle(self, j, monitor, triggered, time.time, validity_status)
        except asyncio.CancelledError:
            scan_job_abort(self, j, True, None, time.time)
            raise
        except Exception as error:
            scan_job_abort(self, j, False, error, time.time)
        finally:
            if token is not None:
                self.job_connection.get().close()
                self.job_connection.reset(token)
            if monitor:
                self.finish_monitor(self.get('jobs', j['id']))

    def finish_monitor(self, job):
        now = time.time()
        with self.db() as db:
            scan_finish_monitor(db, job, now, schedule_slot, dump)

    def record(self,m,p,row,values,coverage_start=None,*,interval_window=None,evaluated=(),job_id=None):
        """Checkpoint and unique event insertion commit together; retries are idempotent."""
        with self.db() as db:
            return scan_record_signals(db, m, p, row, values, coverage_start, interval_window,
                                       evaluated, job_id, self.feed_identity, time.time, dump,
                                       event_chart_url, queue_scan_signal)

    @staticmethod
    def monitor_record(p, body):
        return scan_monitor_record(p, body, uid, time.time)

    async def create_monitor(self, body):
        with self.db() as db:
            return scan_monitor_create(db, body, False, uid, time.time, dump, set_monitor_routes, validate_plan, JobConflict)

    def create_stock_watch(self, body):
        with self.db() as db:
            return scan_monitor_create(db, body, True, uid, time.time, dump, set_monitor_routes, validate_plan, JobConflict)

    def set_monitor_flags(self,ident,**changes):
        with self.db() as db:
            return scan_monitor_flags(db, ident, changes, time.time, dump, JobConflict)

    async def delete_monitor(self, ident):
        now = time.time()
        with self.db() as db:
            jobs = scan_monitor_delete(db, self, ident, now, dump, set_monitor_routes)
        tasks = [self.runners[job_id] for job_id in jobs if job_id in self.runners]
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks,return_exceptions=True)
        return {'deleted':True,'id':ident}

    def update_monitor(self, ident, body, changed):
        with self.db() as db:
            return scan_monitor_edit(db, ident, body, changed, time.time, uid, dump, set_monitor_routes, JobConflict)

    async def monitor_session(self, monitor, market, now, fixed=False, valid_at=None):
        current = now if valid_at is None else valid_at
        gate = ScanSessionGate(monitor, market, now, bool(fixed), current, active_session, fixed_now)
        for previous in gate.passes():
            day = gate.day(previous)
            if day is None:
                continue
            key = (market, self.feed_identity(), day)
            cached = gate.cached(self, key)
            if cached is None:
                symbol = 'US.SPY' if market == 'US' else 'SH.600000'
                try:
                    days = await asyncio.to_thread(self.calendar.days, symbol)
                except Exception as exc:
                    gate.remember(self, key, None, str(exc))
                    raise
                cached = gate.remember(self, key, days, None)
            window = gate.resolve(cached, day, previous)
            if window is not None:
                return window
        return None

    def monitor_markets(self, monitor, workspace=None):
        scope = monitor['plan'].get('scope',{})
        if not monitor.get('follow_watchlists',True) and monitor.get('targets') is not None:
            return {market_of(t['symbol']) for t in monitor['targets']}
        if scope.get('market') or scope.get('kind') in ('symbols','members'):
            return scope_markets(scope)
        if workspace is None:
            with self.db() as db:
                row = db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()
            workspace = json.loads(row[0]) if row else {}
        snapshot = scope_snapshot(scope,workspace)
        return {market_of(code) for group in snapshot['selected_groups'] for code in group['symbols']}

    def schedule_state(self, monitor, now, workspace):
        """A read-only projection: rendering a list must never subscribe to a feed."""
        return scan_schedule_state(self, monitor, now, workspace, active_session, fixed_now)

    async def monitor_due(self, monitor, now):
        if validity_status(monitor, now) != 'active':
            return False,None
        fixed = bool(monitor.get('schedule'))
        slot = int(now//60)*60 if fixed else None
        if fixed and slot<=monitor.get('last_schedule_slot',0):
            return False,None
        markets = self.monitor_markets(monitor)
        for market in markets:
            if await self.monitor_session(monitor,market,now,fixed):
                return True,slot
        return False,None

    async def schedule(self):
        while True:
            try:
                for monitor, now in ScanScheduleTick(self, time.time):
                    try:
                        due, slot = await self.monitor_due(monitor, now)
                        if due:
                            await self.submit(monitor['plan'], monitor, schedule_update=ScanScheduleTick.changes(slot))
                    except Exception as error:
                        ScanScheduleTick.failure(self, monitor, now, error, uid, time.time, dump)
            except asyncio.CancelledError:
                raise
            except Exception:
                __import__('logging').exception('Scanner scheduler failed')
            await asyncio.sleep(5)

    async def start(self):
        self.init()
        scan_restart(self, time.time)
        self.worker = asyncio.create_task(self.schedule())

    async def stop(self):
        if self.worker:self.worker.cancel()
        for task in list(self.tasks):task.cancel()
        await asyncio.gather(*self.tasks,*([self.worker] if self.worker else []),return_exceptions=True)
