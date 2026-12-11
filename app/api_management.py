"""Operator-only API inventory and scoped token administration.

Installed only on the HTTPS application, behind its session and CSRF middleware.
No master credential is forwarded to the browser.
"""
import json
import os
import sqlite3
import urllib.request
from contextlib import contextmanager
from fastapi import HTTPException
from pydantic import BaseModel, Field
from nasmarket_scan_native import scoped_inventory, scoped_token_list, scoped_token_revoke
from .scan_api import API_SCOPES, issue_token


@contextmanager
def token_db():
    path = os.getenv('DB_PATH', '/data/market.sqlite3')
    db = sqlite3.connect('file:' + path + '?mode=rw', uri=True, timeout=10)
    db.row_factory = sqlite3.Row
    try:
        with db:
            yield db
    finally:
        db.close()


def market_schema():
    url = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
    with urllib.request.urlopen(url + '/openapi.json', timeout=10) as response:
        return json.load(response)


class TokenRequest(BaseModel):
    name: str = Field(min_length=1, max_length=100)
    scopes: list[str] = Field(default=['read'], min_length=1, max_length=len(API_SCOPES))


def install(app):
    from .agent_settings import install as install_agent_settings
    from .market_analysis import install as install_market_analysis
    install_agent_settings(app, token_db)
    install_market_analysis(app, token_db, archive_path=lambda: os.getenv('DB_PATH', '/data/market.sqlite3'))
    from .notification_api import install as install_notifications
    install_notifications(app, token_db)
    prefix = '/api/trade/api-management'

    @app.get(prefix + '/inventory', tags=['API management'])
    def inventory():
        return scoped_inventory(app, market_schema)

    @app.get(prefix + '/tokens', tags=['API management'])
    def tokens():
        try:
            return scoped_token_list(token_db, True)
        except sqlite3.Error:
            raise HTTPException(503, 'API 凭证库暂不可用')

    @app.post(prefix + '/tokens', tags=['API management'])
    def create(body: TokenRequest):
        try:
            return issue_token(token_db, body.name.strip() or 'API', body.scopes)
        except ValueError as exc:
            raise HTTPException(422, str(exc))
        except sqlite3.Error:
            raise HTTPException(503, 'API 凭证库暂不可用')

    @app.delete(prefix + '/tokens/{ident}', tags=['API management'])
    def revoke(ident: str):
        try:
            return scoped_token_revoke(token_db, ident, True)
        except sqlite3.Error:
            raise HTTPException(503, 'API 凭证库暂不可用')
