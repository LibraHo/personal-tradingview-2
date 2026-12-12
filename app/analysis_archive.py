"""Durable chart reports scoped to the requesting browser's archive key."""
import json
import sqlite3
from datetime import datetime, timezone


from nasmarket_scan_native import ConnectedReportArchive, ReportArchive as _native_archive, analysis_archive_owner


def timestamp():
    return datetime.now(timezone.utc).isoformat(timespec='milliseconds')


class ReportArchive:
    def __init__(self, connect_db, database_path=None, market=False):
        self.connect_db = connect_db
        self.database_path = database_path
        self.market = market

    def _store(self):
        if self.database_path is None:
            return ConnectedReportArchive(self.connect_db)
        path = self.database_path()
        # In-memory, URI and adapted SQLite connections retain their caller's connection semantics.
        if not path or str(path) == ':memory:' or str(path).startswith('file:'):
            return ConnectedReportArchive(self.connect_db)
        if not self.market and any(ch in str(path) for ch in '%?#'):
            return ConnectedReportArchive(self.connect_db)
        if any((kind, sqlite3.PrepareProtocol) in sqlite3.adapters for kind in (str, int)):
            return ConnectedReportArchive(self.connect_db)
        from .native_cache import database_error
        return _native_archive(path, self.market, database_error)

    owner = staticmethod(analysis_archive_owner)

    def save(self, token, job_id, chart, started, report):
        completed = timestamp()
        result = {**report, 'started': started, 'completed': completed}
        fields = (self.owner(token), job_id, chart.symbol, chart.period, chart.mode, started, completed,
                  json.dumps(result, ensure_ascii=False))
        self._store().save(fields)
        return result

    def page(self, token, before):
        return self._store().page(self.owner(token), before)

    def get(self, token, job_id):
        payload = self._store().get(self.owner(token), job_id)
        return json.loads(payload) if payload is not None else None
