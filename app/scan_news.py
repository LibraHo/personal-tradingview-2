"""Bind the chart process's Rust news projection to the scanner's SQLite transaction."""
import json
import time
import uuid

from .entry_urls import event_chart_url
from .notifications import queue_scan_signal, set_monitor_routes

PROGRESS = "SELECT payload FROM scan_checkpoints WHERE monitor_id=? AND symbol='CN' AND period='news'"
SAVE = "INSERT OR REPLACE INTO scan_checkpoints VALUES(?,'CN','news',?)"


def encode(value):
    return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(',', ':'))


def create(service):
    from nasmarket_news import news_watch
    from .scan_service import JobConflict

    # Do the first cache load outside the write lock. Never replay existing headlines.
    batch = json.loads(news_watch('', '{}', True))
    with service.db() as db:
        db.execute('BEGIN IMMEDIATE')
        if db.execute("SELECT 1 FROM scan_monitors WHERE json_extract(payload,'$.news_trigger')=1").fetchone():
            raise JobConflict('已有新闻监控，请在监控任务里查看或恢复')
        now = time.time()
        key = uuid.uuid4().hex
        title = '重要新闻与计划风险'
        plan = dict(id=key, version=1, name=title, scope=dict(kind='watchlist', market='CN'),
                    live=False, periods=['1d'], rules=[], join='all', lookback=1)
        monitor = dict(id=key, name=title, plan_id=key, plan=plan, plan_version=1,
                       news_trigger=True, news_revision=batch['revision'], news_hits=0,
                       enabled=True, activated_at=now, updated=now, next_run=0,
                       validity=dict(mode='always'), interval_seconds=30,
                       trading_only=False, follow_watchlists=True, backfill=False,
                       session_windows=None, schedule=None, event_mode='on_enter')
        db.execute('INSERT INTO scan_monitors VALUES(?,?,?)', (key, encode(monitor), now))
        set_monitor_routes(db, key, [])
        db.execute(SAVE, (key, encode(batch['seen'])))
        return key


def tick(service, task):
    from nasmarket_news import news_watch

    key, rev = task['id'], task.get('news_revision', '')
    with service.db() as db:
        row = db.execute(PROGRESS, (key,)).fetchone()
    packet = news_watch(rev, row[0] if row else '{}', not rev or not row)
    if not packet:
        return
    batch = json.loads(packet)
    with service.db() as db:
        db.execute('BEGIN IMMEDIATE')
        row = db.execute('SELECT payload FROM scan_monitors WHERE id=?', (key,)).fetchone()
        if not row:
            return
        current = json.loads(row[0])
        if (not current.get('news_trigger') or not current['enabled']
                or current['updated'] != task['updated'] or current.get('news_revision', '') != rev):
            return  # paused, deleted, edited or advanced while projecting
        now = time.time()
        for event in batch['hits']:
            event.update(event_id=uuid.uuid4().hex, monitor_id=key, plan_id=key, plan_version=1,
                         market='CN', period='1d', session_mode='regular', status='matched',
                         detected_at=now, time=now, close_time=now, confirmed=True, confirmation='confirmed',
                         delivery_kind='realtime', conditions=[], checks=[], match=True, valid=True,
                         chart_url=event_chart_url(event['symbol'], '1d', 'regular'))
            cursor = db.execute('INSERT INTO scan_events(event_id,monitor_id,symbol,payload) VALUES(?,?,?,?)',
                                (event['event_id'], key, event['symbol'], encode(event))).lastrowid
            queue_scan_signal(db, event, cursor)
            current.update(news_hits=current['news_hits'] + 1, news_last=event['monitor_name'], news_at=now)
        current.update(news_revision=batch['revision'], force_run=False, last_run=now,
                       last_error='', schedule_retry_after=0, next_run=0)
        db.execute(SAVE, (key, encode(batch['seen'])))
        db.execute('UPDATE scan_monitors SET payload=? WHERE id=?', (encode(current), key))
