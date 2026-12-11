"""Durable scan jobs, versioned plans, monitoring and incremental signal events."""
import asyncio
import hashlib
import os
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
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError
from .scan_engine import validate_plan, evaluate, HistoryShortage
from .scan_history import ScanBars, due_close, next_change
from .stock_watch_signals import STRUCTURE_LINES
from .scan_calendar import TradingCalendar
from .scan_session_data import extended_bars, session_values, us_segments
from .radar import SYMBOL, BOARD, save_labels, select_feed
from .monitor_sessions import ZONES, active_session, fixed_now, market_of, scope_markets, validate_windows, market_segments
from .scan_audit import execution_plan, scope_snapshot, scope_summary, job_summary


_native_batch = None
if os.getenv('NAS_MARKET_RUST_COMPARE', '0') == '1':
    try:
        from nasmarket_scan_native import ScanBatch as _native_batch
    except ImportError:
        pass


def needs_raw_prices(plan):
    return any(rule[side]['name'] in ('CHIEF_RESONANCE', 'CHIEF_RESONANCE_PANE')
               for rule in plan['rules'] for side in ('left', 'right'))


def dump(value): return json.dumps(value, ensure_ascii=False, allow_nan=False)
def uid(): return uuid.uuid4().hex


ACTIVE_STATUSES = ('queued', 'running', 'pausing', 'cancelling')
TERMINAL_STATUSES = ('completed', 'partial', 'cancelled', 'failed', 'interrupted')
PROGRESS_FIELDS = ('phase', 'phase_started_at', 'current_symbol', 'current_period', 'done', 'matched_count', 'updated')


class JobConflict(ValueError):
    pass


def validate_schedule(schedule):
    if schedule is None:
        return None
    if not isinstance(schedule, dict) or schedule.get('kind') != 'daily':
        raise ValueError('定时配置 kind 须为 daily')
    times = schedule.get('times', [])
    if not isinstance(times, list) or not 1 <= len(times) <= 24:
        raise ValueError('每天须设置 1–24 个扫描时间')
    import re
    if any(not isinstance(value, str) or not re.fullmatch(r'(?:[01]\d|2[0-3]):[0-5]\d', value) for value in times):
        raise ValueError('扫描时间格式须为 HH:MM')
    weekdays = schedule.get('weekdays', [0, 1, 2, 3, 4])
    if not isinstance(weekdays, list) or not weekdays or any(type(day) is not int or not 0 <= day <= 6 for day in weekdays):
        raise ValueError('weekdays 使用 0（周一）至 6（周日）')
    timezone = schedule.get('timezone', 'Asia/Shanghai')
    try:
        ZoneInfo(timezone)
    except (ZoneInfoNotFoundError, TypeError, ValueError):
        raise ValueError('定时时区无效')
    return {'kind': 'daily', 'times': sorted(set(times)), 'weekdays': sorted(set(weekdays)), 'timezone': timezone}


def schedule_slot(schedule, now, upcoming=False):
    if monitor_sessions._native_slot is not None and type(schedule) is dict:
        slot = monitor_sessions._native_slot(schedule, now, upcoming)
        if slot is not None:
            return slot[0]
    zone = ZoneInfo(schedule['timezone'])
    local = datetime.fromtimestamp(now, zone)
    days = range(8) if upcoming else [0]
    for offset in days:
        day = local + timedelta(days=offset)
        if day.weekday() not in schedule['weekdays']:
            continue
        slots = [day.replace(hour=int(value[:2]), minute=int(value[3:]), second=0, microsecond=0).timestamp()
                 for value in schedule['times']]
        candidates = [value for value in slots if value > now] if upcoming else [value for value in slots if value <= now]
        if candidates:
            return min(candidates) if upcoming else max(candidates)
    return None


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
        with self.db() as db:
            db.execute(ROUTES_SCHEMA)
            db.executescript('''
            CREATE TABLE IF NOT EXISTS scan_plans(id TEXT PRIMARY KEY, version INTEGER, payload TEXT, updated REAL);
            CREATE TABLE IF NOT EXISTS scan_jobs(id TEXT PRIMARY KEY, payload TEXT, updated REAL);
            CREATE TABLE IF NOT EXISTS scan_monitors(id TEXT PRIMARY KEY, payload TEXT, updated REAL);
            CREATE TABLE IF NOT EXISTS scan_deleted_monitors(id TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS scan_events(cursor INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT UNIQUE, monitor_id TEXT, symbol TEXT, payload TEXT);
            CREATE TABLE IF NOT EXISTS scan_run_signals(event_id TEXT PRIMARY KEY, job_id TEXT NOT NULL, reason TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS scan_signals_job ON scan_run_signals(job_id);
            CREATE TABLE IF NOT EXISTS scan_checkpoints(monitor_id TEXT, symbol TEXT, period TEXT, payload TEXT, PRIMARY KEY(monitor_id,symbol,period));
            CREATE TABLE IF NOT EXISTS scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0);
            ''')
        with self.db() as db:
            db.executescript("""
            CREATE TABLE IF NOT EXISTS scan_job_history(id TEXT PRIMARY KEY, created REAL, queued REAL, status TEXT, market TEXT, plan_id TEXT, payload TEXT);
            CREATE TABLE IF NOT EXISTS scan_job_pending_results(job_id TEXT, position INTEGER, payload TEXT NOT NULL,
                PRIMARY KEY(job_id,position));
            CREATE INDEX IF NOT EXISTS scan_job_history_created ON scan_job_history(created DESC,id DESC);
            CREATE INDEX IF NOT EXISTS scan_job_history_monitor ON scan_job_history(json_extract(payload,'$.monitor_id'),created DESC,id DESC);
            CREATE INDEX IF NOT EXISTS scan_job_history_queue ON scan_job_history(status,queued,id);
            CREATE INDEX IF NOT EXISTS scan_monitor_active_jobs ON scan_job_history(json_extract(payload,'$.monitor_id'),created DESC,id DESC)
                WHERE status IN ('queued','running','pausing','paused','cancelling');
            CREATE INDEX IF NOT EXISTS scan_monitor_past_jobs ON scan_job_history(json_extract(payload,'$.monitor_id'),json_extract(payload,'$.finished') DESC,id DESC)
                WHERE status IN ('completed','partial','failed','cancelled','interrupted');
            CREATE TABLE IF NOT EXISTS scan_requests(request_id TEXT PRIMARY KEY, fingerprint TEXT, job_id TEXT, created REAL);
            CREATE INDEX IF NOT EXISTS scan_jobs_status ON scan_jobs(json_extract(payload,'$.status'));
            CREATE INDEX IF NOT EXISTS scan_jobs_finished ON scan_jobs(json_extract(payload,'$.status'),json_extract(payload,'$.finished'));
            CREATE INDEX IF NOT EXISTS scan_jobs_created ON scan_jobs(json_extract(payload,'$.created') DESC);
            CREATE INDEX IF NOT EXISTS scan_jobs_history_order ON scan_jobs(coalesce(json_extract(payload,'$.created'),updated) DESC,id DESC);
            CREATE INDEX IF NOT EXISTS scan_jobs_fingerprint ON scan_jobs(json_extract(payload,'$.fingerprint'));
            """)
            active = db.execute("SELECT id FROM scan_jobs WHERE json_extract(payload,'$.status') IN ('running','pausing','cancelling')").fetchall()
            legacy = db.execute("SELECT id,json_extract(payload,'$.plan') FROM scan_jobs WHERE json_extract(payload,'$.fingerprint') IS NULL AND json_extract(payload,'$.plan') IS NOT NULL").fetchall()
        for row in active:
            job = self.get('jobs', row[0])
            if job['status'] in ('pausing', 'cancelling'):
                job.update(status='paused' if job['status']=='pausing' else 'cancelled',
                           phase='paused' if job['status']=='pausing' else 'cancelled',
                           finished=None if job['status']=='pausing' else time.time())
                self.put('jobs', job)
                continue
            job.update(status='interrupted', phase='interrupted', finished=time.time(), recoverable=True,
                       error='服务重启，任务已中断；可继续完成剩余标的')
            self.put('jobs', job)
            if job.get('monitor_id'):
                self.set_monitor_flags(job['monitor_id'],last_status='interrupted',next_run=0,force_run=True)
        # Commit historical fingerprints together to avoid a disk sync per job at startup.
        migrations = [(('legacy:' if self.feed_identity() else '') + self.fingerprint(json.loads(snapshot), version=1), ident) for ident, snapshot in legacy]
        if migrations:
            with self.db() as db:
                db.executemany("UPDATE scan_jobs SET payload=json_set(payload,'$.fingerprint',?) WHERE id=?", migrations)

        # Build compact legacy history once; polling must not parse every full result payload.
        with self.db() as db:
            missing = db.execute("SELECT j.payload FROM scan_jobs j LEFT JOIN scan_job_history h ON h.id=j.id WHERE h.id IS NULL").fetchall()
            for row in missing:
                self.store_job_summary(db, json.loads(row[0]))

    @staticmethod
    def job_summary_row(job):
        value = job_summary(job)
        created = job.get('created', job.get('updated', time.time()))
        return (job['id'], created, job.get('queued_at', created), job['status'], value['market'],
                job.get('plan', {}).get('id'), dump(value))

    @staticmethod
    def store_job_summary(db, job):
        db.execute('INSERT OR REPLACE INTO scan_job_history VALUES(?,?,?,?,?,?,?)', ScanService.job_summary_row(job))

    def list(self, kind):
        with self.db() as db:
            if kind == 'jobs':
                db.execute('BEGIN')
                return [self.read_job(db, r[0]) for r in db.execute(
                    "SELECT id FROM scan_job_history ORDER BY json_extract(payload,'$.updated') DESC")]
            return [json.loads(r[0]) for r in db.execute('SELECT payload FROM scan_'+kind+' ORDER BY updated DESC')]

    @staticmethod
    def read_job(db, ident):
        row = db.execute('''SELECT j.payload,h.payload FROM scan_jobs j LEFT JOIN scan_job_history h ON h.id=j.id
                            WHERE j.id=?''', (ident,)).fetchone()
        if not row:
            raise KeyError(ident)
        pending = db.execute('SELECT payload FROM scan_job_pending_results WHERE job_id=? ORDER BY position', (ident,))
        return ScanService.hydrate_job(row[0], row[1], (r[0] for r in pending))

    @staticmethod
    def hydrate_job(checkpoint, summary, pending):
        job = json.loads(checkpoint)
        progress = json.loads(summary) if summary else {}
        job.update({key: progress[key] for key in PROGRESS_FIELDS if key in progress})
        for payload in pending:
            result = json.loads(payload)
            job['results'].append(result)
            if result['status'] == 'failed':
                job['failures'].append(result)
        return job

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
            if kind == 'jobs':
                db.execute('BEGIN')
                return self.read_job(db, ident)
            row=db.execute('SELECT payload FROM scan_'+kind+' WHERE id=?',(ident,)).fetchone()
        if not row: raise KeyError(ident)
        return json.loads(row[0])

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
            monitor_id = value['id'] if kind=='monitors' else value.get('monitor_id') if kind=='jobs' else None
            if monitor_id:
                db.execute('BEGIN IMMEDIATE')
                if self.monitor_deleted(db,monitor_id):
                    if kind=='monitors':
                        raise KeyError(monitor_id)
                    return self.read_job(db,value['id'])
            if kind=='plans':
                db.execute('INSERT OR REPLACE INTO scan_plans VALUES(?,?,?,?)',(value['id'],value['version'],dump(value),value['updated']))
            else: db.execute('INSERT OR REPLACE INTO scan_'+kind+' VALUES(?,?,?)',(value['id'],dump(value),value['updated']))
            if kind=='jobs':
                # A lifecycle transition checkpoints the full job, including pending results.
                db.execute('DELETE FROM scan_job_pending_results WHERE job_id=?', (value['id'],))
                self.store_job_summary(db, value)
        return value

    def save_progress(self, job, result=None):
        job['updated'] = time.time()
        progress = {key: job[key] for key in PROGRESS_FIELDS}
        progress['failure_count'] = len(job['failures'])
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
            if job.get('monitor_id'):
                db.execute('BEGIN IMMEDIATE')
                if self.monitor_deleted(db,job['monitor_id']):
                    return
            if result is not None:
                db.execute('INSERT INTO scan_job_pending_results VALUES(?,?,?)',
                           (job['id'], job['done'], dump(result)))
            db.execute("UPDATE scan_job_history SET payload=json_patch(payload, ?) WHERE id=? AND status='running'",
                       (dump(progress), job['id']))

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
        requested_market = market
        names = {}
        markets = (market,) if market else ('CN','US')
        feed = getattr(self.main, 'market_data', None)
        with self.db() as db:
            row = db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()
            tables = {value[0] for value in db.execute(
                "SELECT name FROM sqlite_master WHERE name IN ('radar_cache','scan_symbol_labels')")}
            for scope in markets:
                pattern = 'US.*' if scope == 'US' else 'S[HZ].*'
                for capability in ('catalog', 'names'):
                    reader = select_feed(feed, scope, capability)
                    source = reader.provider.source_id if reader else 'opend'
                    if source == 'opend' and capability == 'names':
                        names.update(db.execute('SELECT symbol,name FROM symbol_names WHERE symbol GLOB ?', (pattern,)))
                    elif source == 'opend' and 'radar_cache' in tables:
                        for cached in db.execute("SELECT payload FROM radar_cache WHERE key LIKE ?", ('catalog:'+scope+':%',)):
                            names.update((item['symbol'], item['name']) for item in json.loads(cached[0]).get('rows',[]) if item.get('name'))
                    elif 'scan_symbol_labels' in tables:
                        names.update(db.execute(
                            'SELECT symbol,name FROM scan_symbol_labels WHERE source=? AND capability=? AND symbol GLOB ?',
                            (source, capability, pattern)))
        ws=json.loads(row[0]) if row else {}
        groups=[]
        for market,v in ws.get('markets',{'US':ws}).items():
            if requested_market and market!=requested_market:continue
            for g in v.get('groups',[]):
                groups.append({**g,'id':market+':'+g['id'],'market':market})
        return {'groups':groups,'names':names}

    async def resolve(self, scope, cached_names_only=False, snapshot=None, market_available=None, frozen_boards=None):
        market=scope.get('market')
        watch=self.watchlists(market); groups=snapshot['selected_groups'] if snapshot else watch['groups']; result={}
        def in_market(code):return not market or (code.startswith('US.') if market=='US' else code.startswith(('SH.','SZ.')))
        def add(code,group='',name=''):
            if not SYMBOL.fullmatch(code): raise ValueError('标的代码无效：'+code)
            if not in_market(code):return
            r=result.setdefault(code,{'symbol':code,'name':name or watch['names'].get(code,code),'groups':[]})
            if group and group not in r['groups']: r['groups'].append(group)
        kind=scope.get('kind','all')
        if kind in ('all','groups','favorites'):
            for g in groups:
                if kind=='groups' and g['id'] not in scope.get('groups',[]): continue
                if kind=='favorites' and not g['id'].endswith(':radar-favorites'): continue
                for code in g.get('symbols',[]): add(code,g['name'])
        elif kind=='symbols':
            for code in scope.get('symbols',[]):
                if not in_market(code):raise ValueError('所选代码不属于当前市场：'+code)
                add(code)
                for g in groups:
                    if code in g.get('symbols',[]): add(code,g['name'])
        elif kind=='members':
            for board in scope.get('symbols',[]):
                if not in_market(board):raise ValueError('所选板块不属于当前市场：'+board)
                if frozen_boards is not None and board in frozen_boards:
                    rows=frozen_boards[board]
                else:
                    if market_available and not await market_available(market_of(board)):
                        continue
                    members=await asyncio.to_thread(self.radar.members,board)
                    if members.get('stale'): raise ValueError('板块成分目录过期')
                    rows=members['rows']
                    if frozen_boards is not None:
                        frozen_boards[board]=[{'symbol':r['symbol'],'name':r['name']} for r in rows]
                for r in rows: add(r['symbol'],board,r['name'])
        else: raise ValueError('扫描范围无效')
        if not result and not market_available: raise ValueError('扫描范围为空')
        if len(result)>10000: raise ValueError('扫描范围超过 10000')
        if cached_names_only:
            return list(result.values())
        feed = getattr(self.main, 'market_data', None)
        missing = [code for code, row in result.items() if row['name'] == code]
        for scope in ('CN', 'US'):
            codes = [code for code in missing if code.startswith('US.') == (scope == 'US')]
            if not codes:
                continue
            reader = select_feed(feed, scope, 'names')
            provider = reader.provider if reader else getattr(self.main, 'bridge', None)
            names_reader = getattr(provider, 'names', None)
            if names_reader:
                for start in range(0, len(codes), 100):
                    batch = codes[start:start+100]
                    received = await asyncio.to_thread(names_reader, batch)
                    names = {code: received[code] for code in batch if received.get(code)}
                    if reader and provider.source_id != 'opend':
                        await asyncio.to_thread(save_labels, self.db, provider.source_id, 'names', names)
                    for code, name in names.items():
                        result[code]['name'] = name
        return list(result.values())

    def launch(self,coro):
        t=asyncio.create_task(coro); self.tasks.add(t); t.add_done_callback(self.tasks.discard)
        return t

    def feed_identity(self):
        feed = getattr(self.main, 'market_data', None)
        if feed is None:
            return ''
        return feed.identity if hasattr(feed, 'identity') else f'{feed.provider.source_id}/{feed.adjustment}'

    def market_sources(self, market=None, raw_prices=False):
        feed = getattr(self.main, 'market_data', None)
        if not feed:
            return {}
        sources = {}
        for scope in (market,) if market else ('CN', 'US'):
            history = select_feed(feed, scope, 'history')
            sources[scope] = {'history': history.provider.source_id, 'adjustment': history.adjustment,
                              'live': select_feed(feed, scope, 'live').provider.source_id,
                              'calendar': select_feed(feed, scope, 'trading_days').provider.source_id}
            if raw_prices:
                sources[scope]['adjustment'] = 'none'
            if hasattr(feed, 'metadata'):
                with history.using_adjustment('none') if raw_prices and 'none' in history.provider.adjustments else nullcontext():
                    meta = feed.metadata(scope)
                sources[scope].update({key:meta[key] for key in ('live_supported','live_reason') if key in meta})
        return sources

    @staticmethod
    def timing_version(plan):
        periods = set(plan['periods'])
        periods.update(rule['period'] for rule in plan['rules'] if rule.get('period'))
        version = 2 if any(period.endswith('m') for period in periods) else 1
        if needs_raw_prices(plan):
            version += 2
        if any(operand['name']=='MACD' and operand.get('line') in STRUCTURE_LINES
               for rule in plan['rules'] for operand in (rule['left'],rule['right'])):
            version += 4
        return version+8

    def fingerprint(self, plan, *, legacy_timing=False, version=None):
        scope = json.loads(dump(plan.get('scope', {'kind': 'all'})))
        for field in ('groups', 'symbols'):
            if field in scope:
                scope[field] = sorted(set(scope[field]))
        scope.pop('selection', None)
        scope_version = None
        if scope.get('kind', 'all') in ('all', 'groups', 'favorites'):
            with self.db() as db:
                row = db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()
            workspace = json.loads(row[0]) if row else {}
            markets = workspace.get('markets', {'US': workspace})
            selected = []
            for market, value in markets.items():
                if scope.get('market') and scope['market'] != market:
                    continue
                for group in value.get('groups', []):
                    ident = market + ':' + group['id']
                    if scope.get('kind') == 'groups' and ident not in scope.get('groups', []):
                        continue
                    if scope.get('kind') == 'favorites' and group['id'] != 'radar-favorites':
                        continue
                    selected.extend(group.get('symbols', []))
            scope_version = sorted(set(selected))
        rules = []
        for rule in plan['rules']:
            normalized = {key: value for key, value in rule.items() if key != 'name'}
            for key, default in [('period', None), ('offset', 0), ('temporal', 'current'),
                                 ('window', 1), ('min_count', 1), ('max_count', None)]:
                normalized.setdefault(key, default)
            for side in ('left', 'right'):
                normalized[side] = {'line': '', 'params': {}, 'value': 6, 'scale': 1, 'offset': 0, **rule[side]}
            rules.append(normalized)
        content = {'market_feed': self.feed_identity(), 'rules': rules, 'scope': scope, 'scope_version': scope_version,
                   'periods': sorted(set(plan['periods'])), 'join': plan.get('join', 'all'),
                   'lookback': plan.get('lookback', 1), 'live': plan.get('live', True)}
        timing = self.timing_version(plan) if version is None else version
        if timing != 1 and not legacy_timing:
            content['timing_version'] = timing
        return hashlib.sha256(json.dumps(content, sort_keys=True, ensure_ascii=False).encode()).hexdigest()

    def job_view(self, job, reused=False, reuse_reason=None, queue_positions=None):
        value = dict(self.get('jobs', job) if isinstance(job, str) else job)
        total, done = value.get('total', 0), value.get('done', 0)
        value.update(job_id=value['id'], complete=value['status'] in TERMINAL_STATUSES,
                     ready=value['status'] in ('completed', 'partial'),
                     progress_percent=round(100 * done / total, 1) if total else None,
                     elapsed_seconds=max(0, round((value.get('finished') or time.time()) - value.get('created', time.time()))),
                     failure_count=len(value['failures']) if 'failures' in value else value.get('failure_count', 0), reused=reused, reuse_reason=reuse_reason,
                     retry_after_seconds=5 if value['status'] in ACTIVE_STATUSES else None,
                     needs_action=value['status'] in ('paused', 'failed', 'interrupted'),
                     queue_position=None)
        if value['status'] == 'queued':
            if queue_positions is None:
                queued = self.native_queue_rows('positions')
                if queued is None:
                    with self.db() as db:
                        queued = db.execute("SELECT id FROM scan_job_history WHERE status='queued' ORDER BY queued,id").fetchall()
                queue_positions = {row[0]: index + 1 for index, row in enumerate(queued)}
            value['queue_position'] = queue_positions.get(value['id'])
        return value

    def push_audit(self, job):
        if not job.get('push_audit_version'):
            return {'known': False}
        with self.db() as db:
            # The notification worker creates its tables independently on first startup.
            db.execute('BEGIN')
            has_outbox = db.execute("SELECT 1 FROM sqlite_master WHERE name='notification_outbox'").fetchone()
            signals = {eid: {'event_id': eid, 'symbol': symbol, 'period': period, 'confirmation': confirmation,
                             'detected_at': stamp, 'reason': reason, 'deliveries': []}
                       for eid, symbol, period, confirmation, stamp, reason in db.execute(
                           """SELECT s.event_id,e.symbol,json_extract(e.payload,'$.period'),json_extract(e.payload,'$.confirmation'),
                                     json_extract(e.payload,'$.detected_at'),s.reason FROM scan_run_signals s
                              JOIN scan_events e USING(event_id) WHERE s.job_id=? ORDER BY e.cursor""", (job['id'],))}
            if signals and has_outbox:
                for eid, channel_id, name, status, attempts, error, updated in db.execute(
                        """SELECT s.event_id,o.channel_id,coalesce(json_extract(c.payload,'$.name'),o.channel_id),
                                  o.status,o.attempts,o.error,o.updated FROM scan_run_signals s
                           JOIN notification_outbox o USING(event_id) LEFT JOIN notification_channels c ON c.id=o.channel_id
                           WHERE s.job_id=? ORDER BY o.created""", (job['id'],)):
                    signals[eid]['deliveries'].append(dict(channel_id=channel_id,channel=name,status=status,attempts=attempts,error=error,updated=updated))
        return {'known': True, 'signals': list(signals.values())}

    def job_summaries(self, market='', plan_id='', status='', limit=100, cursor=None, include_mixed=False, monitor_id=''):
        clauses, parameters = [], []
        for key, value in [('market', market), ('plan_id', plan_id), ('status', status)]:
            if value:
                clauses.append('(market=? OR market IS NULL)' if key=='market' and include_mixed else key+'=?')
                parameters.append(value)
        if monitor_id:
            clauses.append("json_extract(payload,'$.monitor_id')=?")
            parameters.append(monitor_id)
        if cursor:
            try:
                stamp, ident = cursor.rsplit(':', 1)
                stamp = float(stamp)
                if not __import__('math').isfinite(stamp) or stamp < 0 or not 1 <= len(ident) <= 128:
                    raise ValueError()
            except (ValueError, AttributeError):
                raise ValueError('任务历史游标无效')
            clauses.append('(created<? OR (created=? AND id<?))')
            parameters.extend([stamp, stamp, ident])
        query = 'SELECT payload FROM scan_job_history'
        if clauses:
            query += ' WHERE ' + ' AND '.join(clauses)
        query += ' ORDER BY created DESC,id DESC LIMIT ?'
        with self.db() as db:
            db.execute('BEGIN')
            rows = [json.loads(r[0]) for r in db.execute(query, (*parameters, limit))]
            audited = {row['id']: row for row in rows if row.get('push_audit_version')}
            if audited:
                for row in audited.values():
                    row['push_counts'] = {}
                has_outbox = db.execute("SELECT 1 FROM sqlite_master WHERE name='notification_outbox'").fetchone()
                join = ' LEFT JOIN notification_outbox o USING(event_id)' if has_outbox else ''
                status = "coalesce(o.status,'skipped')" if has_outbox else "'skipped'"
                for job_id, state, count in db.execute(
                        f'SELECT s.job_id,{status},count(*) FROM scan_run_signals s{join} '
                        'WHERE s.job_id IN (SELECT value FROM json_each(?)) GROUP BY 1,2', (dump(list(audited)),)):
                    audited[job_id]['push_counts'][state] = count
            queued = db.execute("SELECT id FROM scan_job_history WHERE status='queued' ORDER BY queued,id").fetchall()
        positions = {row[0]: index + 1 for index, row in enumerate(queued)}
        return [self.job_view(row, queue_positions=positions) for row in rows]

    def plan_results(self, plan, max_age_seconds=86400):
        fingerprint = self.fingerprint(plan)
        with self.db() as db:
            row = db.execute("SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=? OR (json_extract(payload,'$.plan.id')=? AND json_extract(payload,'$.plan.version')=? AND json_extract(payload,'$.monitor_snapshot.follow_watchlists')=0 AND coalesce(json_extract(payload,'$.market_feed'),'')=? AND coalesce(json_extract(payload,'$.timing_version'),1)=?) ORDER BY json_extract(payload,'$.created') DESC LIMIT 1", (fingerprint, plan['id'], plan.get('version'), self.feed_identity(), self.timing_version(plan))).fetchone()
        if not row:
            return {'status': 'not_started', 'ready': False, 'fresh': False, 'job_id': None,
                    'plan_id': plan['id'], 'plan_version': plan.get('version'), 'retry_after_seconds': None}
        job = self.job_view(row[0])
        age = max(0, time.time() - job['finished']) if job.get('finished') else None
        return {**job, 'fresh': bool(job['status']=='completed' and job.get('reuse_before',0)>time.time() and age is not None and age <= max_age_seconds),
                'age_seconds': round(age) if age is not None else None,
                'results': [value for value in job.get('results', []) if value.get('status') == 'matched'],
                'result_complete': job['status'] == 'completed' and not job.get('excluded_markets') and job['done'] == job['total'],
                'requested_plan_id': plan['id'], 'requested_plan_version': plan.get('version')}

    def queue_job(self, ident, monitor=None):
        previous = self.runners.get(ident)
        if previous and not previous.done():
            return
        job = self.get('jobs', ident)
        task = self.launch(self.execute(job, None, job.get('monitor_snapshot') or monitor))
        self.runners[ident] = task
        def finished(completed):
            if self.runners.get(ident) is completed:
                self.runners.pop(ident, None)
        task.add_done_callback(finished)

    async def retry(self, ident, source):
        parent = self.get('jobs', ident)
        if parent['status'] not in ('failed', 'partial'):
            raise JobConflict('仅执行失败或部分完成的任务可以重试')
        monitor = self.get('monitors',parent['monitor_id']) if parent.get('monitor_id') else None
        if monitor and validity_status(monitor, time.time()) != 'active':
            raise JobConflict('此监控已失效，无法重试')
        return await self.submit(parent['plan'], monitor=monitor, source=source, force=True, parent=parent)

    @staticmethod
    def update_due_monitor(db, snapshot, changes):
        # Check the exact state used for the asynchronous calendar lookup while
        # holding the same write transaction that claims this scheduled run.
        row = db.execute('SELECT payload FROM scan_monitors WHERE id=?', (snapshot['id'],)).fetchone()
        if not row or json.loads(row[0]) != snapshot or not snapshot['enabled']:
            return False
        updated = time.time()
        if validity_status(snapshot, updated) != 'active':
            return False
        value = {**snapshot, **changes, 'updated': updated}
        db.execute('UPDATE scan_monitors SET payload=?,updated=? WHERE id=?',
                   (dump(value), updated, snapshot['id']))
        return True

    async def submit(self, p, monitor=None, request_id=None, force=False, reuse_seconds=86400, source='api', parent=None,
                     *, schedule_update=None):
        validate_plan(p)
        fingerprint = self.fingerprint(p) if not parent else 'retry:' + parent['id']
        if parent and parent.get('market_feed', '') != self.feed_identity():
            raise JobConflict('行情源或复权口径已变更，请发起新扫描')
        if parent and parent.get('timing_version', 1) != self.timing_version(p):
            raise JobConflict('K 线时间口径已更新，请发起新扫描')
        if parent:
            request_id = 'retry:' + parent['id']
        monitor_id = monitor['id'] if monitor else None
        now = time.time()
        if request_id is not None and (not isinstance(request_id, str) or not 1 <= len(request_id) <= 128):
            raise ValueError('request_id 长度须为 1–128')
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if monitor_id and self.monitor_deleted(db,monitor_id):
                if schedule_update is not None:
                    return None
                raise JobConflict('此监控已删除')
            row = db.execute('SELECT fingerprint,job_id FROM scan_requests WHERE request_id=?', (request_id,)).fetchone() if request_id else None
            if row:
                if row[0] != fingerprint:
                    stored = db.execute("SELECT coalesce(json_extract(payload,'$.timing_version'),1) FROM scan_jobs WHERE id=?", (row[1],)).fetchone()
                    if parent or not stored or row[0] not in (self.fingerprint(p,version=stored[0]), self.fingerprint(p,legacy_timing=True)):
                        raise JobConflict('同一 request_id 已用于不同扫描参数')
                return self.job_view(row[1], True, 'request_id')
            row = db.execute("""SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
                AND json_extract(payload,'$.monitor_id') IS ?
                AND json_extract(payload,'$.status') IN ('queued','running','pausing','paused','cancelling')
                ORDER BY json_extract(payload,'$.created') LIMIT 1""", (fingerprint, monitor_id)).fetchone()
            reason = 'active_job'
            if not row and not force and not monitor and reuse_seconds > 0:
                row = db.execute("""SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
                    AND json_extract(payload,'$.status')='completed'
                    AND json_extract(payload,'$.reuse_before')>? AND json_extract(payload,'$.monitor_id') IS NULL
                    AND json_extract(payload,'$.finished')>=? ORDER BY json_extract(payload,'$.finished') DESC LIMIT 1""",
                    (fingerprint, now, now - reuse_seconds)).fetchone()
                reason = 'fresh_result'
            ident = row[0] if row else uid()
            if schedule_update is not None and not self.update_due_monitor(db, monitor, {**schedule_update, 'last_job': ident}):
                return None
            if row:
                if request_id:
                    db.execute('INSERT INTO scan_requests VALUES(?,?,?,?)', (request_id, fingerprint, ident, now))
                reused = True
            else:
                workspace_row = db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()
                workspace = json.loads(workspace_row[0]) if workspace_row else {}
                snapshot = scope_snapshot(p.get('scope', {'kind':'all'}), workspace, monitor if monitor and not monitor.get('follow_watchlists', True) else None)
                job = {'id': ident, 'plan': json.loads(dump(p)), 'monitor_id': monitor_id,
                       'execution_plan': execution_plan(p), 'audit_version': 1,
                       'scope_snapshot': snapshot, 'scope_summary': scope_summary(snapshot),
                       'fingerprint': fingerprint, 'timing_version': self.timing_version(p), 'market_feed': self.feed_identity(),
                       'market_sources': self.market_sources(p.get('scope', {}).get('market'), needs_raw_prices(p)), 'status': 'queued', 'phase': 'queued',
                       'source': 'monitor' if monitor else source, 'created': now, 'queued_at': now,
                       'monitor_snapshot': json.loads(dump(monitor)) if monitor else None,
                       'started': None, 'finished': None, 'total': 0, 'done': 0, 'results': [],
                       'failures': [], 'matched_count': 0, 'controls': [], 'updated': now}
                if monitor:
                    job['push_audit_version'] = 1
                if schedule_update and schedule_update.get('last_schedule_slot') is not None:
                    job['trigger_slot']=schedule_update['last_schedule_slot']
                if parent:
                    if monitor:
                        job['session_trigger'] = parent.get('session_trigger',parent['created'])
                        if 'trigger_slot' in parent:
                            job['trigger_slot'] = parent['trigger_slot']
                    job.update(retry_of=parent['id'], execution_plan=parent.get('execution_plan') or job['execution_plan'])
                    for key in ('scope_snapshot','scope_summary','targets'):
                        if key in parent:
                            job[key] = parent[key]
                    successful = {(r['symbol'],r['period']) for r in parent.get('results',[]) if r['status'] != 'failed'}
                    if job.get('targets'):
                        original_periods = parent.get('retry_periods', {})
                        remaining = {t['symbol']:[period for period in original_periods.get(t['symbol'],p['periods']) if (t['symbol'],period) not in successful] for t in job['targets']}
                        job['targets'] = [t for t in job['targets'] if remaining[t['symbol']]]
                        job['retry_periods'] = remaining
                db.execute('INSERT INTO scan_jobs(id,payload,updated) VALUES(?,?,?)', (ident, dump(job), now))
                self.store_job_summary(db, job)
                if request_id:
                    db.execute('INSERT INTO scan_requests VALUES(?,?,?,?)', (request_id, fingerprint, ident, now))
                reused = False
        if not reused:
            self.queue_job(ident, monitor)
        return self.job_view(ident, reused, reason if reused else None)

    async def control(self, ident, action):
        job = self.get('jobs', ident)
        state = job['status']
        now = time.time()
        if action not in ('pause', 'resume', 'cancel'):
            raise ValueError('操作须为 pause、resume 或 cancel')
        if action == 'resume' and job.get('monitor_id') and validity_status(self.get('monitors', job['monitor_id']), now) != 'active':
            raise JobConflict('此监控已失效，无法继续')
        if native_cache.job_command is not None and type(state) is str and type(action) is str:
            if not native_cache.job_command(job, state, action, now, JobConflict):
                return self.job_view(job)
        elif action == 'resume':
            if state in ('queued', 'running'):
                return self.job_view(job)
            if state not in ('paused', 'interrupted', 'pausing'):
                raise JobConflict('只有暂停或中断的任务可以继续')
            if state == 'pausing':
                job['status'] = 'running'
            else:
                job.update(status='queued', phase='queued', queued_at=now, finished=None, error=None)
        elif action == 'pause':
            if state in ('paused', 'pausing'):
                return self.job_view(job)
            if state not in ('queued', 'running'):
                raise JobConflict('当前任务不能暂停')
            job['status'] = 'paused' if state == 'queued' else 'pausing'
            if job['status'] == 'paused':
                job.update(phase='paused', paused_at=now)
        else:
            if state in TERMINAL_STATUSES:
                return self.job_view(job)
            job['status'] = 'cancelling' if state in ('running', 'pausing', 'cancelling') else 'cancelled'
            if job['status'] == 'cancelled':
                job.update(phase='cancelled', finished=now)
        job.setdefault('controls', []).append({'action': action, 'time': now})
        self.put('jobs', job)
        if job['status'] == 'cancelled' and job.get('monitor_id'):
            self.finish_monitor(job)
        task = self.runners.get(ident)
        if job['status'] in ('paused', 'cancelled') and task and not task.done():
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
        if action == 'resume' and job['status'] == 'queued':
            monitor = self.get('monitors', job['monitor_id']) if job.get('monitor_id') else None
            self.queue_job(ident, monitor)
        return self.job_view(ident)

    def halt_requested(self, job):
        ident = job['id']
        path = self.native_database if native_cache.job_control_state is not None and type(ident) is str else None
        row = NotImplemented
        if path is not None:
            try:
                row = native_cache.job_control_state(path, ident, native_cache.database_error, self.job_connection.get())
            except sqlite3.DatabaseError:
                pass
        if row is NotImplemented:
            with self.db() as db:
                row = db.execute("SELECT status,json_extract(payload,'$.controls') FROM scan_job_history WHERE id=?",
                                 (ident,)).fetchone()
        state, controls = row
        job['controls'] = json.loads(controls) if controls else []
        if state in ('paused', 'cancelled', 'interrupted'):
            return True
        if state == 'pausing':
            job.update(status='paused', phase='paused', paused_at=time.time())
        elif state == 'cancelling':
            job.update(status='cancelled', phase='cancelled', finished=time.time())
        else:
            return False
        self.put('jobs', job)
        return True

    async def load(self, symbol, period, live=False, mode='regular', session_end=None, review_close=None):
        def check_window():
            if session_end is not None and time.time() >= session_end:
                raise ValueError('已到监控时段结束时间')

        if mode not in ('regular', 'extended', 'all'):
            raise ValueError('行情时段无效')
        if not symbol.startswith('US.') and mode != 'regular':
            raise ValueError('A 股仅支持常规交易时段')
        if not period.endswith('m'):
            mode = 'regular'
        feed = select_feed(getattr(self.main, 'market_data', None), symbol, 'history')
        if mode == 'all' and feed and getattr(feed.provider,'overnight',True) is False:
            raise ValueError('当前美股行情源未启用隔夜行情')
        # OpenD constructs US 2h/4h bars from native 60m bars. Perform that
        # aggregation against the actual exchange calendar, including early closes.
        aggregate = symbol.startswith('US.') and period in ('120m','240m') and feed and feed.provider.source_id == 'opend'
        source_period = '60m' if aggregate else period

        check_window()
        status_reader = getattr(feed.provider, 'history_status', None) if feed else None
        if status_reader:
            status = await asyncio.to_thread(status_reader, symbol)
            if status.get('stale'):
                raise ValueError('行情过期：'+str(status.get('history_notice') or status.get('error') or feed.provider.source_id))
        days=await asyncio.to_thread(self.calendar.days,symbol)
        if not days:
            raise ValueError('缺少交易日历，无法确认最新收线')
        rows=ScanBars(self.main,symbol,period,mode,source_period,aggregate,days,session_end)
        key=(symbol,source_period,mode)
        now=time.time()
        rows.valid_until=next_change(days,symbol,source_period,mode,now,live)
        required=due_close(days,symbol,period,mode,now)
        native_due=due_close(days,symbol,source_period,mode,now) if aggregate else required
        zone=ZONES[market_of(symbol)]
        now_local=datetime.fromtimestamp(now,zone)
        # Catch up the tail across weekends, holidays and disconnections. Older
        # indicator history is obtained independently via adjacent, dated pages.
        known,success,latest=await asyncio.to_thread(self.main.sync_state,key) if hasattr(self.main,'sync_state') else (0,0,None)
        anchor=min(t for t in (latest,native_due,now) if t is not None)
        tail_days=max(2,(now_local.date()-datetime.fromtimestamp(anchor,zone).date()).days+2)
        if period in ('1w','1mo'):
            tail_days+=7 if period=='1w' else 31  # period-start labels
        if hasattr(self.main,'retention_days'):
            tail_days=min(tail_days,self.main.retention_days(source_period,symbol))
        if hasattr(self.main,'read_bars'):
            cached=await asyncio.to_thread(getattr(self.main,'read_scan_bars',self.main.read_bars),key,max(known,tail_days) if latest is None or now-latest<=tail_days*86400 else tail_days,10000)
            await rows.merge(cached)

        def current():
            if not rows or required is None:
                return False
            closed=next((r for r in reversed(rows) if r['confirmed'] and r['close_time']==required),None)
            if closed is None:
                return False
            if aggregate and native_due:
                native=extended_bars([rows.native[t] for t in sorted(rows.native)],source_period,us_segments(days,mode),time.time())
                last_native=next((r for r in reversed(native) if r['confirmed'] and r['close_time']==native_due),None)
                final_piece=next((r for r in reversed(native) if r['confirmed'] and r['close_time']==required),None)
                if not last_native or not final_piece:
                    return False
                proofs=[r for r in native if closed['open_time']<r['close_time']<=required]+[last_native]
            else:
                proofs=[closed]
            if hasattr(self.main,'read_scan_bars') and any(r.get('observed_at',0)<r['close_time'] for r in proofs):
                return False
            # The live mainland two-hour indicator also needs the active half-day.
            if live and market_of(symbol)=='CN' and period=='120m' and str(now_local.date()) in days:
                minute=now_local.hour*60+now_local.minute
                if 570<=minute<690 or 780<=minute<900:
                    start=now_local.replace(hour=9 if minute<690 else 13,minute=30 if minute<690 else 0,second=0,microsecond=0)
                    if rows[-1]['open_time']<start.timestamp():
                        return False
            return True

        freshness=native_due or required or now
        # A live preview within a session can change before the next close.
        minute=now_local.hour*60+now_local.minute
        segments=us_segments(days,mode) if mode!='regular' else {}
        if mode=='regular':
            intraday_open=any(a<=minute<b and kind=='regular' for a,b,kind in
                              market_segments(market_of(symbol),days.get(str(now_local.date()))))
        else:
            intraday_open=any(a<=now<b for segments_on_day in segments.values() for a,b,_ in segments_on_day)
        if current() and success>=freshness and (not live or not intraday_open or now-success<=getattr(self.main,'REFRESH',120)):
            return rows

        for attempt in range(2):
            rows.check()
            try:
                if hasattr(self.main,'scan_tail'):
                    payload=await self.main.scan_tail(symbol,source_period,mode,tail_days)
                else:
                    payload=await self.main.bars(symbol,source_period,mode,tail_days,10000,bool(attempt or rows))
                if payload.get('stale'):
                    raise ValueError('行情过期，收盘后刷新失败：'+str(payload.get('history_notice') or payload.get('error') or '数据源返回过期行情'))
                if rows.scope and payload.get('series_revision',rows.scope)!=rows.scope:
                    raise ValueError('行情复权口径已变更')
            except Exception:
                if attempt:raise
                await asyncio.sleep(3.2)
                continue
            await rows.merge(payload['bars'])
            if rows.native:
                rows.cursor=min(rows.native)
            _,success,_=await asyncio.to_thread(self.main.sync_state,key) if hasattr(self.main,'sync_state') else (0,0,None)
            if current() and success>=freshness:
                return rows
        label=datetime.fromtimestamp(required,zone).isoformat(timespec='minutes') if required else '交易日历内无已收线'
        raise ValueError(f'重新读取后仍未覆盖应有的收盘行情 {label}（{period} K 线缺失或延迟）')

    async def evaluate_history(self,data,plan,period,monitor,symbol):
        since=None
        checkpoint=0
        if monitor:
            with self.db() as db:
                saved=db.execute('SELECT payload FROM scan_checkpoints WHERE monitor_id=? AND symbol=? AND period=?',
                                 (monitor['id'],symbol,period)).fetchone()
            state=json.loads(saved[0]) if saved else {}
            if (state.get('plan_id'),state.get('plan_version'),state.get('market_feed',''))==(plan['id'],plan['version'],self.feed_identity()):
                checkpoint=state.get('time',0)
            since=checkpoint or monitor.get('activated_at')
        lookback=plan.get('lookback',1)
        if monitor and monitor.get('backfill') and not checkpoint:
            lookback=max(lookback,50)
        requested={**plan,'lookback':lookback}
        periods={period,*[r['period'] for r in plan['rules'] if r.get('period')]}
        revalidated=set()
        while True:
            for key in periods:
                rows=data[key]
                if isinstance(rows,ScanBars):
                    rows.check()
                    if time.time()>=rows.valid_until:
                        if key in revalidated:
                            raise ValueError(f'{key} 行情已进入下一周期，请重新检查')
                        revalidated.add(key)
                        data[key]=await self.load(symbol,key,live=plan.get('live',True),mode=rows.mode,session_end=rows.session_end)
            try:
                if checkpoint and data[period][0]['time']>checkpoint:
                    raise HistoryShortage(period,len(data[period])+1,len(data[period]))
                result=await asyncio.to_thread(evaluate,data,requested,period,len(data[period]) if monitor else None,
                                               strict=True,since=since)
                if all(time.time()<getattr(data[key],'valid_until',float('inf')) for key in periods):
                    return result
            except HistoryShortage as shortage:
                rows=data[shortage.period]
                if not isinstance(rows,ScanBars) or not await rows.older(shortage.needed):
                    raise ValueError(f'{shortage}；可用历史已到边界') from shortage

    async def execution_session(self, job, market):
        monitor = self.get('monitors', job['monitor_id'])
        if monitor.get('validity_revision') != (job.get('monitor_snapshot') or {}).get('validity_revision'):
            return None
        if not monitor['enabled'] or validity_status(monitor, time.time()) != 'active' or monitor['plan']['id'] != job['plan']['id'] or monitor['plan']['version'] != job['plan']['version']:
            return None
        now = time.time()
        trigger = job.get('trigger_slot',job.get('session_trigger',job['created']))
        if not 0 <= now-trigger < 86460:
            return None
        session = await self.monitor_session(monitor,market,trigger,bool(monitor.get('schedule')),valid_at=now)
        validity = monitor.get('validity') or {}
        if session and validity.get('mode') == 'until':
            session = replace(session, deadline=min(session.deadline, validity['expires_at']))
        if session and session.start <= time.time() < session.deadline:
            return session
        return None

    async def execute(self, j, targets, monitor):
        token = None
        try:
            async with self.serial:
                if native_cache.job_session is not None and self.native_database is not None:
                    token = self.job_connection.set(native_cache.job_session())
                if self.halt_requested(j):
                    return
                j = self.get('jobs', j['id'])
                if j.get('market_feed', '') != self.feed_identity():
                    raise ValueError('行情源或复权口径已变更，请发起新扫描')
                if j.get('timing_version', 1) != self.timing_version(j['plan']):
                    if j.get('done'):
                        raise ValueError('K 线时间口径已更新，请发起新扫描')
                    j.update(timing_version=self.timing_version(j['plan']), fingerprint=self.fingerprint(j['plan']))
                j.update(status='running', started=j.get('started') or time.time(), phase='resolving_scope',
                         phase_started_at=time.time(), finished=None)
                self.put('jobs', j)
                p = j.get('execution_plan') or j['plan']
                raw_prices = needs_raw_prices(p)
                targets = j.get('targets') or (monitor or {}).get('targets') or targets
                scope = p.get('scope', {'kind':'all'})
                async def available(market):
                    return await self.execution_session(j,market)
                eligible_markets = set()
                candidate_markets = {market_of(t['symbol']) for t in targets} if targets else scope_markets(scope)
                if monitor:
                    for market in candidate_markets:
                        if await available(market):
                            eligible_markets.add(market)
                    if not eligible_markets:
                        status = validity_status(self.get('monitors', monitor['id']), time.time())
                        reason = {'expired':'监控已到期','triggered':'一次性监控已触发'}.get(status,'已停用或已离开本次监控时段')
                        j.update(status='cancelled', phase='finished', finished=time.time(), error=reason)
                        self.put('jobs',j)
                        return
                freeze_scope = monitor and not monitor.get('follow_watchlists',True) and targets is None
                frozen_boards = dict(monitor.get('frozen_boards',{})) if freeze_scope and scope.get('kind')=='members' else None
                if targets is None:
                    options = {'snapshot':j['scope_snapshot']} if j.get('scope_snapshot', {}).get('basis')=='submission_watchlists' else {}
                    if monitor:
                        options['market_available']=available
                    if frozen_boards is not None:
                        options['frozen_boards']=frozen_boards
                    targets = await self.resolve(scope, cached_names_only=True, **options)
                    if j['results']:
                        known = {target['symbol'] for target in targets}
                        for result in j['results']:
                            if result['symbol'] not in known:
                                targets.append({key:result[key] for key in ('symbol','name','groups') if key in result})
                                known.add(result['symbol'])
                        j['scope_recovered'] = True
                periods_by_symbol = j.get('retry_periods', {})
                if freeze_scope:
                    current_monitor = self.get('monitors', monitor['id'])
                    if (not current_monitor['follow_watchlists'] and current_monitor['plan']==monitor['plan'] and
                        current_monitor.get('activated_at')==monitor.get('activated_at')):
                        if frozen_boards is None or set(scope['symbols'])<=frozen_boards.keys():
                            current_monitor['targets'] = targets
                            current_monitor.pop('frozen_boards',None)
                            current_monitor['scope_snapshot'] = j.get('scope_snapshot')
                        else:
                            current_monitor['frozen_boards'] = frozen_boards
                        with self.db() as db:
                            changes = {key:current_monitor.get(key) for key in ('targets','frozen_boards','scope_snapshot')}
                            db.execute("""UPDATE scan_monitors SET payload=json_patch(payload,?),updated=?
                                          WHERE id=? AND json_extract(payload,'$.activated_at')=?
                                          AND NOT json_extract(payload,'$.follow_watchlists')""",
                                       (dump(changes),time.time(),monitor['id'],monitor['activated_at']))
                if monitor:
                    covered = {market_of(t['symbol']) for t in targets}
                    if scope.get('kind')=='members':
                        covered.update(scope_markets(scope))
                    j['excluded_markets'] = sorted(covered - eligible_markets)
                    targets = [t for t in targets if market_of(t['symbol']) in eligible_markets]
                batch = _native_batch(p, periods_by_symbol, j['results']) if _native_batch is not None else None
                total = batch.total(targets) if batch else sum(len(periods_by_symbol.get(t['symbol'], p['periods'])) for t in targets)
                j.update(targets=targets, total=total)
                if self.halt_requested(j):
                    return
                self.put('jobs', j)
                completed = set() if batch else {(row['symbol'], row['period']) for row in j['results']}
                triggered = None
                for target in targets:
                    if triggered:
                        break
                    symbol = target['symbol']
                    if batch:
                        remaining, needed = batch.work(symbol)
                    else:
                        remaining = [period for period in periods_by_symbol.get(symbol,p['periods']) if (symbol, period) not in completed]
                        needed = list(dict.fromkeys(remaining + [rule['period'] for rule in p['rules'] if rule.get('period')]))
                    if not remaining:
                        continue
                    data, errors = {}, {}
                    for period in needed:
                        current_session = await available(market_of(symbol)) if monitor else None
                        if monitor and not current_session:
                            break
                        options = {'mode':current_session.mode,'session_end':current_session.deadline} if current_session else {}
                        if current_session and current_session.close_for(period) is not None:
                            options['review_close']=current_session.close_for(period)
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
                        row = {**target, 'period': period, 'market': 'US' if symbol.startswith('US.') else 'CN'}
                        if current_session:
                            row['session_mode'] = current_session.mode if period.endswith('m') else 'regular'
                        try:
                            if batch:
                                batch.check_inputs(period, errors)
                            else:
                                required = set([period] + [rule['period'] for rule in p['rules'] if rule.get('period')])
                                failures = [key + ': ' + value for key, value in errors.items() if key in required]
                                if failures:
                                    raise ValueError('; '.join(failures))
                            with self.scan_phase(j, 'evaluating', symbol, period):
                                with self.main.chart_prices(symbol, 'none') if raw_prices else nullcontext():
                                    values = await self.evaluate_history(data,p,period,monitor,symbol)
                            if self.halt_requested(j):
                                return
                            if monitor and not await available(market_of(symbol)):
                                break
                            coverage_start = values[0]['time']
                            interval_window = None
                            evaluated = values
                            if monitor and current_session:
                                values = session_values(values, data[period], current_session, period, time.time())
                                if current_session.close_for(period) is not None:
                                    row['review_close']=current_session.close_for(period)
                                elif market_of(symbol)=='CN' and period.endswith('m') and not monitor.get('schedule'):
                                    interval_window = (current_session.start, current_session.end)
                            if batch:
                                expiry = batch.project(row, values, data, period, time.time)
                            else:
                                found = [value for value in values[-p.get('lookback', 1):] if value['match']]
                                value = (found[-1] if found else values[-1]) if values else {
                                    'match':False, 'valid':False, 'checks':[], 'note':'所选时段尚无符合时间要求的 K 线'}
                                providers = sorted({bar['provider'] for key in required for bar in data[key] if bar.get('provider')})
                                row.update(value, status='matched' if value['match'] else 'unmatched',
                                           source=data[period][-1].get('provider', 'nas_cache'), bar_providers=providers,
                                           adjustment=data[period][-1].get('adjustment'), data_time=data[period][-1]['time'], detected_at=time.time())
                                expiry=min(getattr(data[key],'valid_until',int(time.time()//60)*60+60) for key in required)
                            j['reuse_before']=min(expiry,j.get('reuse_before',expiry))
                            if monitor and (values or interval_window):
                                triggered = self.record(monitor, p, row, values, coverage_start=coverage_start,
                                                        interval_window=interval_window, evaluated=evaluated, job_id=j['id'])
                                if triggered is False:
                                    break
                                if triggered:
                                    row.update(triggered, status='matched')
                        except Exception as error:
                            if self.halt_requested(j):
                                return
                            row.update(status='failed', error=str(error), detected_at=time.time())
                            j['failures'].append(row)
                        j['results'].append(row)
                        j['done'] += 1
                        j['matched_count'] = j.get('matched_count', 0) + int(row['status'] == 'matched')
                        self.save_progress(j, row)
                        if triggered:
                            j['stop_reason'] = 'once_triggered'
                            break
                if self.halt_requested(j):
                    return
                incomplete = monitor and not triggered and j['done'] < j['total']
                if incomplete:
                    expired = validity_status(self.get('monitors', monitor['id']), time.time()) == 'expired'
                    j['error'] = '监控已到期，本次检查结束' if expired else '已离开监控时段，剩余标的将在下个时段重新检查'
                status = ('partial' if j['done'] else 'cancelled') if incomplete else ('partial' if j['failures'] else 'completed')
                j.update(status=status, phase='finished',
                         finished=time.time(), current_symbol=None, current_period=None)
                self.put('jobs', j)
        except asyncio.CancelledError:
            current = self.get('jobs', j['id'])
            if current['status'] in ('pausing', 'cancelling'):
                self.halt_requested(current)
            elif current['status'] not in ('queued', 'paused', 'cancelled'):
                current.update(status='interrupted', phase='interrupted', finished=time.time(), recoverable=True,
                               error='服务关闭；可继续完成剩余标的')
                self.put('jobs', current)
            raise
        except Exception as error:
            current = self.get('jobs', j['id'])
            if current['status'] in ('pausing', 'cancelling'):
                self.halt_requested(current)
            else:
                current.update(status='failed', phase='failed', finished=time.time(), error=str(error))
                self.put('jobs', current)
        finally:
            if token is not None:
                self.job_connection.get().close()
                self.job_connection.reset(token)
            if monitor:
                self.finish_monitor(self.get('jobs', j['id']))

    def finish_monitor(self, job):
        now = time.time()
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute('SELECT payload FROM scan_monitors WHERE id=?',(job['monitor_id'],)).fetchone()
            if not row:
                return
            current=json.loads(row[0])
            current.update(last_job=job['id'], last_run=now, last_status=job['status'], updated=now,
                           last_error=job.get('error') or (str(len(job.get('failures', []))) + ' 个标的数据失败' if job.get('failures') else None))
            if job['status'] == 'completed':
                current['last_success'] = now
            current['next_run'] = schedule_slot(current['schedule'], now, upcoming=True) if current.get('schedule') else now + current['interval_seconds']
            if validity_status(current, now) != 'active':
                stop_monitor(current)
            db.execute('UPDATE scan_monitors SET payload=?,updated=? WHERE id=?',(dump(current),now,job['monitor_id']))

    def record(self,m,p,row,values,coverage_start=None,*,interval_window=None,evaluated=(),job_id=None):
        """Checkpoint and unique event insertion commit together; retries are idempotent."""
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if self.monitor_deleted(db,m['id']):
                return False
            stored = db.execute('SELECT payload FROM scan_monitors WHERE id=?', (m['id'],)).fetchone()
            if stored:
                current = json.loads(stored[0])
                if (not current.get('enabled', True) or current.get('plan_id', p['id']) != p['id'] or
                    current.get('plan_version', p['version']) != p['version'] or current.get('validity_revision') != m.get('validity_revision')):
                    return False
                m = {**m, **current}
            if validity_status(m, time.time()) != 'active':
                return False
            triggered = None
            old=db.execute('SELECT payload FROM scan_checkpoints WHERE monitor_id=? AND symbol=? AND period=?',(m['id'],row['symbol'],row['period'])).fetchone()
            state=json.loads(old[0]) if old else {'time':0,'matched':False,'confirmed':False}
            if state.get('market_feed', '') != self.feed_identity() or state.get('plan_id', p['id']) != p['id'] or state.get('plan_version', p['version']) != p['version']:
                old=None
                state={'time':0,'matched':False,'confirmed':False}
            if old and (coverage_start if coverage_start is not None else values[0]['time'])>state['time'] and state['time']:
                # Expose bounded recovery rather than silently claiming full backfill.
                raise ValueError('恢复检查点早于当前可用历史窗口；存在信号缺口，需要补充历史数据后重试')
            # A polling window may end between two checks. On the next allowed
            # check, finish the previous window using confirmed candles only.
            prior = state.get('interval_window')
            if interval_window and prior and prior[1] <= interval_window[0] and prior[1] > m.get('interval_changed_at',0):
                values = [v for v in evaluated if v['confirmed'] and prior[0] < v['close_time'] <= prior[1]] + values
            if not old and m.get('backfill'):values=values[-50:]
            reason = '没有新的有效 K 线'
            for v in values:
                if not v['valid'] or v['time']<state['time']: continue
                if v['time']==state['time'] and state.get('confirmed'): continue
                after_activation=v['close_time']>=m['activated_at']
                eligible=m.get('backfill',False) or after_activation or (v['confirmed'] and v['close_time']==row.get('review_close'))
                new_match=v['match'] and (not state['matched'] or (m.get('event_mode')=='each_bar' and v['time']>state['time']) or (v['time']==state['time'] and v['confirmed'] and not state.get('confirmed')))
                if not v['match']:
                    reason = '未满足监控条件'
                elif not eligible:
                    reason = '信号早于监控启用时间'
                else:
                    reason = '持续命中，未形成新的触发事件'
                if eligible and new_match:
                    detected_at = time.time()
                    if validity_status(m, detected_at) != 'active':
                        triggered = False
                        break
                    identity=f"{m['id']}:{p['id']}:{p['version']}:{row['symbol']}:{row['period']}:{v['time']}:{v['confirmed']}"
                    eid=hashlib.sha256(identity.encode()).hexdigest()
                    event={**row,**v,'status':'matched','event_id':eid,'monitor_id':m['id'],'plan_id':p['id'],'plan_version':p['version'],
                        'conditions':p['rules'],'monitor_name':m.get('name') or p.get('name'),'detected_at':detected_at,'confirmation':'confirmed' if v['confirmed'] else 'preview',
                        'delivery_kind':'delayed' if time.time()-v['close_time']>max(m['interval_seconds']*2,180) else 'realtime',
                        'chart_url':event_chart_url(row['symbol'],row['period'],row.get('session_mode'))}
                    inserted=db.execute('INSERT OR IGNORE INTO scan_events(event_id,monitor_id,symbol,payload) VALUES(?,?,?,?)',(eid,m['id'],row['symbol'],dump(event))).rowcount
                    if inserted and job_id:
                        cursor = db.execute('SELECT cursor FROM scan_events WHERE event_id=?',(eid,)).fetchone()[0]
                        skip = queue_scan_signal(db, event, cursor)
                        db.execute('INSERT INTO scan_run_signals VALUES(?,?,?)',(eid,job_id,skip))
                    if inserted and (m.get('validity') or {}).get('mode') == 'once':
                        triggered = v
                        if stored:
                            stop_monitor(current)
                            current.update(triggered_event_id=eid, triggered_at=detected_at, updated=detected_at)
                            db.execute('UPDATE scan_monitors SET payload=?,updated=? WHERE id=?',(dump(current), detected_at, m['id']))
                state={'market_feed':self.feed_identity(),'time':v['time'],'matched':v['match'],'confirmed':v['confirmed'],'plan_id':p['id'],'plan_version':p['version']}
                if triggered:
                    break
            if job_id:
                row['signal_note'] = reason
            if interval_window:
                state.update(interval_window=interval_window,market_feed=self.feed_identity(),plan_id=p['id'],plan_version=p['version'])
            db.execute('INSERT OR REPLACE INTO scan_checkpoints VALUES(?,?,?,?)',(m['id'],row['symbol'],row['period'],dump(state)))
            return triggered

    @staticmethod
    def monitor_record(p, body):
        interval=body.get('interval_seconds',120)
        schedule=validate_schedule(body.get('schedule'))
        if type(interval) is not int or not 30<=interval<=86400: raise ValueError('扫描间隔须为 30–86400 秒')
        if body.get('event_mode','on_enter') not in ('on_enter','each_bar'):raise ValueError('事件模式无效')
        m={'event_mode':body.get('event_mode','on_enter'),'id':uid(),'plan_id':p['id'],'plan_version':p['version'],'plan':p,'name':body.get('name',p.get('name','监控')),
            'interval_seconds':interval,'follow_watchlists':body.get('follow_watchlists',True),'backfill':body.get('backfill',False),
            'session_windows':validate_windows(body.get('session_windows')),
            'schedule':schedule,'trading_only':body.get('trading_only',True),'enabled':body.get('enabled',True),'activated_at':time.time(),'next_run':0}
        # Frozen scopes are captured by the first background task, so configuration stays fast.
        m['validity'] = normalize_validity(body.get('validity'), m['activated_at'])
        return m

    async def create_monitor(self, body):
        request=body.get('request_id')
        if request:
            ident=uuid.uuid5(uuid.NAMESPACE_URL,'nas-market/group-monitor/'+request).hex
            parameters={key:value for key,value in body.items() if key!='request_id'}
            if normalize_validity(parameters.get('validity')) == {'mode':'always'}:
                parameters.pop('validity',None)
            if parameters.get('push_channel_ids') is not None:
                parameters['push_channel_ids']=sorted(set(parameters['push_channel_ids']))
            digest=hashlib.sha256(json.dumps(parameters,sort_keys=True,ensure_ascii=False).encode()).hexdigest()
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if request:
                if self.monitor_deleted(db,ident):
                    raise JobConflict('此请求创建的监控已删除，请重新新增监控')
                row=db.execute('SELECT payload FROM scan_monitors WHERE id=?',(ident,)).fetchone()
                if row:
                    existing=json.loads(row[0])
                    if existing.get('request_digest')!=digest:
                        raise JobConflict('此请求已用于另一组监控配置')
                    return existing
            row=db.execute('SELECT payload FROM scan_plans WHERE id=?',(body['plan_id'],)).fetchone()
            if not row:
                raise KeyError(body['plan_id'])
            monitor=self.monitor_record(json.loads(row[0]),body)
            monitor['updated']=time.time()
            if request:
                monitor.update(id=ident,request_digest=digest)
            if body.get('push_channel_ids') is not None:
                monitor['start_notice_channels'] = set_monitor_routes(db, monitor['id'], body['push_channel_ids'], new_monitor=monitor)
            db.execute('INSERT INTO scan_monitors VALUES(?,?,?)',(monitor['id'],dump(monitor),monitor['updated']))
        return monitor

    def create_stock_watch(self, body):
        symbol = body['symbol']
        if not SYMBOL.fullmatch(symbol):
            raise ValueError('标的代码无效')
        market = 'US' if symbol.startswith('US.') else 'CN'
        scope = {'kind':'symbols', 'symbols':[symbol], 'market':market, 'selection':'watch'}
        plan = validate_plan({**body['plan'], 'scope':scope})
        fingerprint = [plan,body['event_mode'],body['interval_seconds']]
        if body.get('push_channel_ids') is not None:
            fingerprint.append(sorted(set(body['push_channel_ids'])))
        if body.get('session_windows') or body.get('schedule'):
            fingerprint.append({'session_windows':validate_windows(body.get('session_windows')),'schedule':validate_schedule(body.get('schedule'))})
        validity = normalize_validity(body.get('validity'))
        if validity['mode'] != 'always':
            fingerprint.append(validity)
        digest = hashlib.sha256(dump(fingerprint).encode()).hexdigest()
        ident = uuid.uuid5(uuid.NAMESPACE_URL, 'nas-market/stock-watch/'+body['request_id']).hex
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if self.monitor_deleted(db,ident):
                raise JobConflict('此请求创建的盯盘任务已删除，请重新新增监控')
            row = db.execute('SELECT payload FROM scan_monitors WHERE id=?', (ident,)).fetchone()
            if row:
                monitor = json.loads(row[0])
                if monitor.get('request_digest') != digest:
                    raise JobConflict('此请求已用于另一组盯盘条件')
                return monitor
            now = time.time()
            plan.update(id=uid(), version=1, updated=now)
            monitor = self.monitor_record(plan, {**body, 'follow_watchlists':False, 'name':symbol+' · '+plan['name']})
            monitor.update(id=ident, request_digest=digest, updated=now)
            if body.get('push_channel_ids') is not None:
                monitor['start_notice_channels'] = set_monitor_routes(db, ident, body['push_channel_ids'], new_monitor=monitor)
            db.execute('INSERT INTO scan_plans VALUES(?,?,?,?)', (plan['id'],1,dump(plan),now))
            db.execute('INSERT INTO scan_monitors VALUES(?,?,?)', (ident,dump(monitor),now))
        return monitor

    @staticmethod
    def monitor_deleted(db, ident):
        return db.execute('SELECT 1 FROM scan_deleted_monitors WHERE id=?',(ident,)).fetchone() is not None

    def set_monitor_flags(self,ident,**changes):
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute('SELECT payload FROM scan_monitors WHERE id=?', (ident,)).fetchone()
            if not row:
                return False
            now = time.time()
            if validity_status(json.loads(row[0]), now) != 'active':
                if changes.get('enabled'):
                    raise JobConflict('此监控已失效，请先修改有效期')
                stop_monitor(changes)
            cursor=db.execute('UPDATE scan_monitors SET payload=json_patch(payload,?),updated=? WHERE id=?',
                              (dump({**changes,'updated':now}),now,ident))
            return cursor.rowcount==1

    async def delete_monitor(self, ident):
        now = time.time()
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            if not db.execute('DELETE FROM scan_monitors WHERE id=?',(ident,)).rowcount:
                if self.monitor_deleted(db,ident):
                    return {'deleted':True,'id':ident}
                raise KeyError(ident)
            # Keep the identity retired so late writes and stock-watch retries cannot recreate it.
            db.execute('INSERT INTO scan_deleted_monitors VALUES(?)',(ident,))
            set_monitor_routes(db,ident,[])
            db.execute('DELETE FROM scan_checkpoints WHERE monitor_id=?',(ident,))
            jobs=db.execute("""SELECT id FROM scan_job_history WHERE json_extract(payload,'$.monitor_id')=?
                AND status IN ('queued','running','pausing','paused','cancelling')""",(ident,)).fetchall()
            for (job_id,) in jobs:
                job=self.read_job(db,job_id)
                job.update(status='cancelled',phase='cancelled',finished=now,updated=now,recoverable=False,
                           error='监控任务已删除',current_symbol=None,current_period=None)
                job.setdefault('controls',[]).append({'action':'cancel','time':now,'reason':'monitor_deleted'})
                db.execute('UPDATE scan_jobs SET payload=?,updated=? WHERE id=?',(dump(job),now,job_id))
                db.execute('DELETE FROM scan_job_pending_results WHERE job_id=?',(job_id,))
                self.store_job_summary(db,job)
        tasks=[self.runners[job_id] for (job_id,) in jobs if job_id in self.runners]
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks,return_exceptions=True)
        return {'deleted':True,'id':ident}

    def update_monitor(self, ident, body, changed):
        with self.db() as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute('SELECT payload FROM scan_monitors WHERE id=?',(ident,)).fetchone()
            if not row:
                raise KeyError(ident)
            monitor = json.loads(row[0])
            now = time.time()
            was_terminal = validity_status(monitor, now) != 'active'
            if was_terminal:
                stop_monitor(monitor)
            if 'validity' in changed:
                new_validity = normalize_validity(body.get('validity'))
                if new_validity != normalize_validity(monitor.get('validity')):
                    normalize_validity(new_validity, now)
                    monitor.update(validity=new_validity, validity_revision=uid())
                    if was_terminal:
                        monitor['activated_at'] = now
                        db.execute('DELETE FROM scan_checkpoints WHERE monitor_id=?', (ident,))
                    monitor.pop('triggered_event_id', None)
                    monitor.pop('triggered_at', None)
                body['validity'] = new_validity
            if 'enabled' in changed and body['enabled'] and validity_status(monitor, now) != 'active':
                raise JobConflict('此监控已失效，请先修改有效期')
            if 'push_channel_ids' in changed:
                set_monitor_routes(db, ident, body['push_channel_ids'])
            if 'plan_id' in changed:
                row = db.execute('SELECT payload FROM scan_plans WHERE id=?',(body['plan_id'],)).fetchone()
                if not row:
                    raise KeyError(body['plan_id'])
                plan = json.loads(row[0])
                monitor.update(plan=plan,plan_version=plan['version'],activated_at=time.time())
                db.execute('DELETE FROM scan_checkpoints WHERE monitor_id=?', (ident,))
            if 'plan_id' in changed or ('follow_watchlists' in changed and
                                        monitor.get('follow_watchlists',True)!=body['follow_watchlists']):
                monitor.pop('targets',None)
                monitor.pop('frozen_boards',None)
                monitor.pop('scope_snapshot',None)
            if 'session_windows' in changed:
                body['session_windows']=validate_windows(body.get('session_windows'))
            if 'schedule' in changed:
                body['schedule'] = validate_schedule(body.get('schedule'))
            if any(key in changed and monitor.get(key)!=body.get(key) for key in ('enabled','schedule','session_windows')):
                monitor['interval_changed_at'] = now
            if changed & {'session_windows','schedule', 'interval_seconds', 'plan_id', 'trading_only'}:
                monitor['next_run'] = 0
                monitor.pop('schedule_retry_after',None)
                monitor.pop('last_schedule_slot',None)
            monitor.update({key:body[key] for key in changed if key!='push_channel_ids'},updated=time.time())
            db.execute('UPDATE scan_monitors SET payload=?,updated=? WHERE id=?',(dump(monitor),monitor['updated'],ident))
        return monitor

    async def monitor_session(self, monitor, market, now, fixed=False, valid_at=None):
        # At 20:00 ET the previous day's last bar and tomorrow's overnight open share a clock minute.
        current = now if valid_at is None else valid_at
        local = datetime.fromtimestamp(now,ZONES[market])
        close_boundary = fixed and market=='US' and (local.hour,local.minute)==(20,0)
        for previous in ((True,False) if close_boundary else (False,)):
            for kind in ('WHOLE','MORNING','AFTERNOON'):
                if fixed and not fixed_now(monitor,market,now,kind):
                    continue
                possible = active_session(monitor,market,now,kind,fixed,previous)
                if possible and possible.start <= current < possible.deadline:
                    break
            else:
                continue  # Reject off-clock intervals before consulting the feed.
            day = possible.trade_day
            key = (market,self.feed_identity(),day)
            cached = self.session_calendars.get(key)
            if not cached or current >= cached[0]:
                self.session_calendars = {k:v for k,v in self.session_calendars.items() if current<v[0]}
                symbol = 'US.SPY' if market=='US' else 'SH.600000'
                try:
                    days = await asyncio.to_thread(self.calendar.days,symbol)
                except Exception as exc:
                    self.session_calendars[key] = (current+60,None,str(exc))
                    raise
                cached = self.session_calendars[key] = (current+900,days,None)
            if cached[1] is None:
                raise ValueError(cached[2])
            kind = cached[1].get(day)
            if fixed and not fixed_now(monitor,market,now,kind):
                continue
            window = active_session(monitor,market,now,kind,fixed,previous)
            if window and window.start <= current < window.deadline:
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
        if not monitor.get('enabled'):
            return 'paused'
        state='outside_session'
        markets=self.monitor_markets(monitor,workspace)
        if not markets:
            return 'waiting'
        for market in markets:
            clock=datetime.fromtimestamp(now,ZONES[market])
            boundary=monitor.get('schedule') and market=='US' and (clock.hour,clock.minute)==(20,0)
            for previous in ((True,False) if boundary else (False,)):
                def window(kind):
                    closing=bool(monitor.get('schedule')) and fixed_now(monitor,market,now,kind)
                    return active_session(monitor,market,now,kind,closing,previous)
                candidate=next((w for kind in ('WHOLE','MORNING','AFTERNOON') if (w:=window(kind))),None)
                if not candidate:
                    continue
                cached=self.session_calendars.get((market,self.feed_identity(),candidate.trade_day))
                if not cached or cached[0]<=now or cached[1] is None:
                    state='calendar_pending'
                    continue
                kind=cached[1].get(candidate.trade_day)
                if kind and window(kind):
                    return 'waiting'
                if not kind and state!='calendar_pending':
                    state='market_closed'
        return state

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
                with self.db() as db:
                    now = time.time()
                    db.execute("""UPDATE scan_monitors SET payload=json_set(payload,'$.enabled',json('false'),'$.next_run',0,'$.force_run',json('false'),'$.updated',?),updated=?
                               WHERE json_extract(payload,'$.enabled') AND json_extract(payload,'$.validity.mode')='until'
                               AND json_extract(payload,'$.validity.expires_at')<=?""", (now,now,now))
                    active = {row[0] for row in db.execute("SELECT json_extract(payload,'$.monitor_id') FROM scan_jobs WHERE json_extract(payload,'$.status') IN ('running','queued','pausing','paused','cancelling')")}
                for monitor in self.list('monitors'):
                    now = time.time()
                    if not monitor['enabled'] or monitor['id'] in active or (not monitor.get('schedule') and monitor.get('next_run', 0) > now):
                        continue
                    if monitor.get('schedule_retry_after',0)>now:
                        continue
                    try:
                        due, slot = await self.monitor_due(monitor, now)
                        if not due:
                            continue
                        changes = {'force_run': False,'schedule_retry_after':0}
                        if slot is not None:
                            changes['last_schedule_slot'] = slot
                        await self.submit(monitor['plan'], monitor, schedule_update=changes)
                    except Exception as error:
                        with self.db() as db:
                            db.execute('BEGIN IMMEDIATE')
                            ident, finished = uid(), time.time()
                            changes = dict(last_error=str(error),last_status='failed',last_job=ident,last_run=finished,
                                           next_run=finished+monitor['interval_seconds'],schedule_retry_after=finished+30)
                            if self.update_due_monitor(db, monitor, changes):
                                job = dict(id=ident,plan=monitor['plan'],monitor_id=monitor['id'],source='monitor',
                                           fingerprint='schedule-error:'+ident,push_audit_version=1,status='failed',phase='failed',
                                           created=now,started=now,updated=finished,finished=finished,total=0,done=0,
                                           error='调度检查失败：'+str(error),results=[],failures=[],matched_count=0)
                                db.execute('INSERT INTO scan_jobs VALUES(?,?,?)',(ident,dump(job),finished))
                                self.store_job_summary(db,job)
            except asyncio.CancelledError:
                raise
            except Exception:
                __import__('logging').exception('Scanner scheduler failed')
            await asyncio.sleep(5)

    async def start(self):
        self.init()
        cutoff = time.time()-600
        recovery = self.native_queue_rows('recovery', cutoff)
        if recovery is None:
            with self.db() as db:
                recovery = db.execute("SELECT payload FROM scan_jobs WHERE json_extract(payload,'$.status')='interrupted' AND updated>=?", (cutoff,)).fetchall()
        for row in recovery:
            job = json.loads(row[0])
            if job.get('monitor_id'):
                with self.db() as db:
                    if self.monitor_deleted(db,job['monitor_id']):
                        continue
            if not job.get('recoverable') and not str(job.get('error', '')).startswith(('服务关闭', '服务重启')):
                continue
            job.update(status='queued', phase='queued', finished=None, error=None)
            job.setdefault('controls', []).append({'action':'resume','time':time.time(),'reason':'service_restart'})
            self.put('jobs', job)
            if job.get('monitor_id'):
                self.set_monitor_flags(job['monitor_id'],force_run=False)
        queued = self.native_queue_rows('startup')
        if queued is None:
            with self.db() as db:
                queued = db.execute("SELECT id,json_extract(payload,'$.monitor_id') FROM scan_jobs WHERE json_extract(payload,'$.status')='queued' ORDER BY coalesce(json_extract(payload,'$.queued_at'),json_extract(payload,'$.created')),id").fetchall()
        for ident, monitor_id in queued:
            try:
                monitor = self.get('monitors', monitor_id) if monitor_id else None
            except KeyError:
                continue  # Removed after reading the queue.
            self.queue_job(ident, monitor)
        self.worker = asyncio.create_task(self.schedule())

    async def stop(self):
        if self.worker:self.worker.cancel()
        for task in list(self.tasks):task.cancel()
        await asyncio.gather(*self.tasks,*([self.worker] if self.worker else []),return_exceptions=True)
