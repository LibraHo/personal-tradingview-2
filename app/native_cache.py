"""Rust history request policy and SQLite cache drivers."""
import http.client
import json
import os
from pathlib import Path
from urllib.parse import urlencode

from nasmarket_scan_native import (BarsRequest, HistoryPage, history_days, history_needs_refresh, history_refresh_span, history_admit, history_receipt,
                                   adapted_history_rows, cached_bars, covering_start, decode_history, history_page_days, history_status, initialize_history,
                                   persist_bars, prune_history, remember_window, save_sync_state, sync_state)

PORT = os.getenv('NAS_MARKET_CACHE_PORT')

read_local = write_local = None
if os.getenv('NAS_MARKET_RUST_HISTORY', '1') != '0':
    try:
        from nasmarket_scan_native import bind_sqlite, read_history
        bind_sqlite()
        read_local = read_history
    except (ImportError, OSError):
        pass


if os.getenv('NAS_MARKET_RUST_HISTORY_WRITE', '1') != '0':
    try:
        from nasmarket_scan_native import bind_sqlite, write_history
        bind_sqlite()
        write_local = write_history
    except (ImportError, OSError):
        pass


read_job = save_job_progress = save_job_checkpoint = job_session = job_control_state = job_command = job_queue_rows = job_submit = None
if os.getenv('NAS_MARKET_RUST_JOBS', '1') != '0':
    try:
        from nasmarket_scan_native import ScanJobSession, bind_sqlite, job_checkpoint, save_job_progress as _save_progress
        from nasmarket_scan_native import save_job_checkpoint as _save_checkpoint
        bind_sqlite()
        from nasmarket_scan_native import job_control_state, job_command, job_queue_rows, job_submit
        save_job_checkpoint = _save_checkpoint
        read_job, save_job_progress, job_session = job_checkpoint, _save_progress, ScanJobSession
    except (ImportError, OSError):
        pass


def database_error(code, message):
    """Match the sqlite3 exception family used by the legacy writer."""
    import sqlite3
    if code is None:
        return sqlite3.DatabaseError(message)
    primary = code & 255
    if primary in (sqlite3.SQLITE_CONSTRAINT, sqlite3.SQLITE_MISMATCH):
        kind = sqlite3.IntegrityError
    elif primary == sqlite3.SQLITE_TOOBIG:
        kind = sqlite3.DataError
    elif primary in (sqlite3.SQLITE_INTERNAL, sqlite3.SQLITE_NOTFOUND):
        kind = sqlite3.InternalError
    elif primary == sqlite3.SQLITE_MISUSE:
        kind = sqlite3.InterfaceError
    elif primary == sqlite3.SQLITE_NOMEM:
        return MemoryError()
    elif primary in (sqlite3.SQLITE_CORRUPT, sqlite3.SQLITE_NOTADB, sqlite3.SQLITE_AUTH,
                     sqlite3.SQLITE_FORMAT, sqlite3.SQLITE_RANGE):
        kind = sqlite3.DatabaseError
    else:
        kind = sqlite3.OperationalError
    error = kind(message)
    error.sqlite_errorcode = code
    # SQLite authorizer actions and limits share values with primary errors.
    prefixes = ('ERROR', 'INTERNAL', 'PERM', 'ABORT', 'BUSY', 'LOCKED', 'NOMEM', 'READONLY',
                'INTERRUPT', 'IOERR', 'CORRUPT', 'NOTFOUND', 'FULL', 'CANTOPEN', 'PROTOCOL',
                'EMPTY', 'SCHEMA', 'TOOBIG', 'CONSTRAINT', 'MISMATCH', 'MISUSE', 'NOLFS',
                'AUTH', 'FORMAT', 'RANGE', 'NOTADB')
    error.sqlite_errorname = next((name for name, value in vars(sqlite3).items()
                                   if value == code and name.removeprefix('SQLITE_').split('_')[0] in prefixes),
                                  'unknown')
    return error


def read(database, scope, key, since, limit):
    symbol, period, mode = key
    query = urlencode(dict(database=str(Path(database).resolve()), scope=scope, symbol=symbol,
                           period=period, mode=mode, since=since, limit=limit))
    try:
        port = int(PORT)
    except (TypeError, ValueError):
        return None
    if not 1 <= port <= 65535:
        return None
    connection = http.client.HTTPConnection('127.0.0.1', port, timeout=6)
    try:
        connection.request('GET', '/internal/cache/bars?' + query)
        response = connection.getresponse()
        if response.status == 200:
            rows = json.loads(response.read())
            if isinstance(rows, list) and all(
                isinstance(row, dict) and row.get('scope') == scope
                and (row.get('symbol'), row.get('period'), row.get('mode')) == key
                for row in rows
            ):
                return rows
    except (OSError, http.client.HTTPException, ValueError):
        pass
    finally:
        connection.close()
    return None
