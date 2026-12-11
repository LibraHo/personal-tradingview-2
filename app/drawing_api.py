"""Scoped chart-object API. No broker or trading dependencies."""
import os
import sqlite3
from functools import partial
from pathlib import Path

from nasmarket_scan_native import (
    DrawingEdit, clean_object, drawing_bearer, drawing_capabilities, drawing_connection,
    drawing_objects, drawing_read, drawing_save, drawing_token as _drawing_token,
    drawing_view, merge_drawings,
)
from fastapi import APIRouter, Depends, HTTPException, Request

_drawing_workspace = None
if os.getenv('NAS_MARKET_RUST_SETTINGS', '1') != '0':
    try:
        from nasmarket_scan_native import bind_sqlite, drawing_workspace
        bind_sqlite()
        _drawing_workspace = drawing_workspace
    except (ImportError, OSError):
        pass

from .native_cache import database_error


PERIODS = set(drawing_capabilities()['periods'])


def token_file():
    return Path(os.getenv('DRAWING_API_TOKEN_FILE', str(Path(os.getenv('DB_PATH', '/data/market.sqlite3')).parent / 'drawing-api-token.txt')))


def drawing_token():
    return _drawing_token(os.getenv('DRAWING_API_TOKEN', ''), token_file())


def authenticate(request: Request):
    expected = drawing_token()
    if not drawing_bearer(request.headers.get('authorization', ''), expected):
        raise HTTPException(401, '需要有效的画线 API Token')


class WorkspaceStore:
    def __init__(self, connect_db, database_path=None):
        self.connect_db = connect_db
        self.database_path = database_path

    def access(self, write, handle):
        def apply(raw, revision):
            return handle(raw, int(revision) if revision is not None else 0)

        path = self.database_path() if self.database_path else None
        if (_drawing_workspace is not None and path and str(path) != ':memory:' and not str(path).startswith('file:')
                and (str, sqlite3.PrepareProtocol) not in sqlite3.adapters):
            return _drawing_workspace(path, write, apply, database_error)
        return drawing_connection(self.connect_db, write, apply)

    def get(self, drawings_only, since):
        return self.access(False, partial(drawing_read, only=drawings_only, since=since))

    def save_browser(self, value, expected):
        return self.access(True, partial(drawing_save, value=value, expected=expected))


def install(app, connect_db, database_path=None):
    store = WorkspaceStore(connect_db, database_path)
    router = APIRouter(prefix='/api/drawings', dependencies=[Depends(authenticate)])

    @router.get('/capabilities')
    def capabilities():
        return drawing_capabilities()

    @router.get('/objects')
    def list_objects(symbol: str | None = None, period: str | None = None):
        return drawing_objects(store, symbol, period)

    @router.post('/objects')
    def create_object(request: Request, body: dict):
        return store.access(True, DrawingEdit.create(body, request.headers.get('if-match')))

    @router.patch('/objects/{identifier}')
    @router.delete('/objects/{identifier}')
    def change_object(identifier: str, request: Request, symbol: str, period: str, kind: str, body: dict | None = None):
        edit = DrawingEdit.change(symbol, period, kind, identifier, request.method == 'DELETE', body, request.headers.get('if-match'))
        return store.access(True, edit)

    @router.put('/visibility')
    def visibility(request: Request, body: dict):
        return store.access(True, DrawingEdit.visibility(body, request.headers.get('if-match')))

    app.include_router(router)
    return store
