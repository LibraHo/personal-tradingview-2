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
    scan_execution_session, scan_monitor_session, scan_schedule_run, scan_monitor_due,
    scan_job_summary_row, scan_hydrate_job, scan_push_audit,
    scan_monitor_markets, scan_visible_job, scan_runner, scan_control, ScanStore, scan_read_job,
    scan_list_records, scan_monitor_deleted, scan_store_summary,
    ScanRun, scan_resolve, ScanSubmission, scan_job_fingerprint, scan_retry_request, scan_job_summaries, scan_plan_results,
    scan_market_sources, scan_load, scan_evaluate_history, validate_schedule, scan_monitor_flags, scan_monitor_edit,
    scan_monitor_delete, scan_monitor_create, scan_monitor_record,
)
from .scan_engine import validate_plan, evaluate, HistoryShortage
from .scan_history import ScanBars
from .scan_io import drive
from .stock_watch_signals import STRUCTURE_LINES
from .scan_calendar import TradingCalendar
from .radar import SYMBOL, BOARD, save_labels, select_feed
from .monitor_sessions import ZONES, active_session, fixed_now, market_of, validate_windows
from nasmarket_scan_native import scan_record_signals, scan_finish_monitor, scan_watchlists, scan_timing_version
from .ledger import storage_path
from .scan_audit import execution_plan


from nasmarket_scan_native import monitor_os_slot, scan_init, scan_restart, scan_schedule_state, ScanScheduleTick, ScanBatch as _native_batch


def dump(value): return json.dumps(value, ensure_ascii=False, allow_nan=False)
def uid(): return uuid.uuid4().hex


_store = ScanStore(sys.modules[__name__])


TERMINAL_STATUSES = ('completed', 'partial', 'cancelled', 'failed', 'interrupted')


class JobConflict(ValueError):
    pass


def schedule_slot(schedule, now, upcoming=False):
    if monitor_sessions._native_slot is not None and type(schedule) is dict:
        slot = monitor_sessions._native_slot(schedule, now, upcoming)
        if slot is not None:
            return slot[0]
    return monitor_os_slot(schedule, now, upcoming)


async def _scan_step(service, job, run, work, phase, symbol, period):
    with service.scan_phase(job, phase, symbol, period) if phase else nullcontext():
        with service.main.chart_prices(symbol, 'none') if phase and run.raw_prices else nullcontext():
            return await work.request(run, service)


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
        return _store.database(self, False)

    @property
    def job_store_path(self):
        return _store.database(self, True)

    def native_queue_rows(self, query, cutoff=None):
        return _store.rows(self, query, cutoff)

    def get(self, kind, ident):
        return _store.get(self, kind, ident)

    def put(self, kind, value):
        return _store.put(self, kind, value)

    def save_progress(self, job, result=None):
        _store.save_progress(self, job, result)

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

    def watchlists(self, market=None, *, request=None):
        if market is not None and market not in ("US","CN"):raise ValueError("市场须为 US 或 CN")
        feed = getattr(self.main, 'market_data', None)
        with self.db() as db:
            path = storage_path(db, self.job_store_path) if getattr(self, "database_path", None) else None
            return scan_watchlists(db, market, feed, select_feed, path, request)

    async def resolve(self, scope, cached_names_only=False, snapshot=None, market_available=None, frozen_boards=None):
        targets = self.watchlists(scope.get('market'), request=(scope, snapshot, SYMBOL))
        return await drive(scan_resolve(targets, self, sys.modules[__name__],
                                        cached_names_only, market_available, frozen_boards))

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
        return submission.submit()

    async def control(self, ident, action):
        path = self.job_store_path if type(ident) is str else None
        value, task = scan_control(self, ident, action, time.time, JobConflict, path, native_cache.database_error)
        if task is not None:
            await asyncio.gather(task, return_exceptions=True)
        return self.job_view(value)

    def halt_requested(self, job):
        return _store.halt(self, job)

    async def load(self, symbol, period, live=False, mode='regular', session_end=None, review_close=None):
        return await drive(scan_load(self, sys.modules[__name__], symbol, period, live, mode, session_end))

    async def evaluate_history(self, data, plan, period, monitor, symbol):
        return await drive(scan_evaluate_history(self, sys.modules[__name__], data, plan, period, monitor, symbol))

    async def execution_session(self, job, market):
        return await drive(scan_execution_session(self, job, market, time.time, replace))

    async def execute(self, j, targets, monitor):
        with ScanRun(self, sys.modules[__name__], j, monitor) as run:
            async with self.serial:
                request = run.start(targets)
                if request is not None:
                    await drive(request)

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
            path = storage_path(db, self.job_store_path) if type(ident) is str else None
            jobs = scan_monitor_delete(db, self, ident, now, dump, set_monitor_routes, path, native_cache.database_error)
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
        return await drive(scan_monitor_session(self, sys.modules[__name__], monitor,
                                                market, now, bool(fixed), valid_at))

    def monitor_markets(self, monitor, workspace=None):
        return scan_monitor_markets(self, monitor, workspace, ZONES, time.time)

    def schedule_state(self, monitor, now, workspace):
        """A read-only projection: rendering a list must never subscribe to a feed."""
        return scan_schedule_state(self, monitor, now, workspace, active_session, fixed_now)

    async def monitor_due(self, monitor, now):
        return await drive(scan_monitor_due(self, monitor, now))

    def schedule_tick(self):
        with self.db() as db:
            path = storage_path(db, self.native_database) if native_cache.job_submit is not None else None
            return ScanScheduleTick(db, path, native_cache.database_error, time.time)

    async def schedule(self):
        while True:
            try:
                await drive(scan_schedule_run(self.schedule_tick(), self, sys.modules[__name__]))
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
