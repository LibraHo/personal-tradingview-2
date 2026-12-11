"""Durable chart reports scoped to the requesting browser's archive key."""
import hashlib
import json
import sqlite3
from datetime import datetime, timezone


try:
    from nasmarket_scan_native import ReportArchive as _native_archive
except ImportError:
    _native_archive = None


def timestamp():
    return datetime.now(timezone.utc).isoformat(timespec='milliseconds')


class ReportArchive:
    def __init__(self, connect_db, database_path=None, market=False):
        self.connect_db = connect_db
        self.database_path = database_path
        self.market = market

    def _store(self):
        if _native_archive is None or self.database_path is None:
            return None
        path = self.database_path()
        # In-memory, URI and adapted SQLite connections retain their caller's connection semantics.
        if not path or str(path) == ':memory:' or str(path).startswith('file:'):
            return None
        if not self.market and any(ch in str(path) for ch in '%?#'):
            return None
        if any((kind, sqlite3.PrepareProtocol) in sqlite3.adapters for kind in (str, int)):
            return None
        from .native_cache import database_error
        return _native_archive(path, self.market, database_error)

    @staticmethod
    def prepare(db):
        db.execute('''CREATE TABLE IF NOT EXISTS chart_reports (
            seq INTEGER PRIMARY KEY, owner TEXT NOT NULL, job_id TEXT UNIQUE NOT NULL,
            symbol TEXT NOT NULL, period TEXT NOT NULL, mode TEXT NOT NULL,
            started TEXT NOT NULL, completed TEXT NOT NULL, report TEXT NOT NULL)''')
        db.execute('CREATE INDEX IF NOT EXISTS chart_reports_owner ON chart_reports(owner, seq DESC)')

    @staticmethod
    def owner(token):
        return hashlib.sha256(token.encode()).hexdigest()

    def save(self, token, job_id, chart, started, report):
        completed = timestamp()
        result = {**report, 'started': started, 'completed': completed}
        fields = (self.owner(token), job_id, chart.symbol, chart.period, chart.mode, started, completed,
                  json.dumps(result, ensure_ascii=False))
        store = self._store()
        if store is not None:
            store.save(fields)
            return result
        with self.connect_db() as db:
            self.prepare(db)
            db.execute('''INSERT INTO chart_reports(owner, job_id, symbol, period, mode, started, completed, report)
                          VALUES(?,?,?,?,?,?,?,?)''', fields)
        return result

    def page(self, token, before):
        store = self._store()
        if store is not None:
            return store.page(self.owner(token), before)
        with self.connect_db() as db:
            self.prepare(db)
            rows = db.execute('''SELECT seq,job_id AS id,symbol,period,mode,started,completed FROM chart_reports
                WHERE owner=? AND seq<? ORDER BY seq DESC LIMIT 31''', (self.owner(token), before)).fetchall()
        return {'reports':[dict(r) for r in rows[:30]], 'next':rows[29]['seq'] if len(rows)>30 else None}

    def get(self, token, job_id):
        store = self._store()
        if store is not None:
            payload = store.get(self.owner(token), job_id)
            return json.loads(payload) if payload is not None else None
        with self.connect_db() as db:
            self.prepare(db)
            row = db.execute('SELECT report FROM chart_reports WHERE owner=? AND job_id=?',
                             (self.owner(token), job_id)).fetchone()
        return json.loads(row[0]) if row else None
