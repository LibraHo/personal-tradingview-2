"""Run unmodified V1 OpenClaw clients against a disposable V2 gateway.

Mount a clean V1 source checkout at /v1:ro, scripts at /checks:ro, and only
tmpfs at /tmp. No NAS databases, live agent homes or production tokens.
"""
import json
import os
import secrets
import socket
import sqlite3
import ssl
import subprocess
import sys
import tempfile
from contextlib import closing, contextmanager
from pathlib import Path

from check_trial_restore import gateway
from check_trial_tls import ORIGIN, certificate, request


def run(root):
    sys.path.insert(0, '/')
    from v1.app import scan_api, drawing_api
    db_path = root / 'market.sqlite3'
    draw_file = root / 'drawing-api-token.txt'
    os.environ.update(DB_PATH=str(db_path), DRAWING_API_TOKEN_FILE=str(draw_file))
    drawing_api.drawing_token()

    @contextmanager
    def connect():
        with closing(sqlite3.connect(db_path)) as db, db:
            yield db

    with connect() as db:
        db.execute('CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, '
                   'scopes TEXT, created REAL, revoked INTEGER DEFAULT 0)')
    scan = scan_api.issue_token(connect, 'offline', ['read'])
    review = scan_api.issue_token(connect, 'offline', ['review:read', 'review:write'])
    cert, key = certificate(root)
    tls = ssl.create_default_context(cafile=str(cert))
    env = dict(PATH='/usr/local/bin:/usr/bin:/bin', HOME=str(root), TMPDIR=str(root),
               LANG='C.UTF-8', OPENBLAS_NUM_THREADS='1', PYTHONDONTWRITEBYTECODE='1',
               DB_PATH=str(db_path), TRADING_DATA_DIR=str(root / 'trade'), TRADING_URL=ORIGIN,
               TRADING_TLS_CERT=str(cert), TRADING_TLS_KEY=str(key), DRAWING_API_TOKEN_FILE=str(draw_file),
               MARKET_INTERNAL_URL='http://127.0.0.1:8000', MARKET_DATA_PROVIDER='disabled',
               BROKER_PROVIDER='disabled', OPEND_HOST='127.0.0.1', MAX_ACTIVE_STREAMS='0',
               NAS_MARKET_QUOTE_TRIAL='1', MARKET_DATA_ROUTES='{"*":{"limit_pool":"disabled"}}')
    for name, item in (('scan', scan), ('review', review)):
        (root / name).write_text(item['token'])
    client = dict(PATH=env['PATH'], HOME=str(root), NAS_MARKET_CA_FILE=str(cert),
                  NAS_MARKET_SCAN_TOKEN_FILE=str(root / 'scan'),
                  NAS_MARKET_REVIEW_TOKEN_FILE=str(root / 'review'),
                  NAS_MARKET_DRAWING_TOKEN_FILE=str(draw_file))

    def invoke(script, *args, payload=None):
        result = subprocess.run([sys.executable, '-B', '/v1/integrations/openclaw/' + script, *args],
                                env=client, input=payload, capture_output=True, timeout=35)
        if result.returncode:
            raise RuntimeError(f'{script} {args[0]} failed, exit {result.returncode}')
        return json.loads(result.stdout)

    with gateway(root, tls, env, secrets.token_urlsafe(28), True):
        for base in ('http://127.0.0.1:8000', ORIGIN):
            client.update(NAS_MARKET_API_URL=base, NAS_MARKET_URL=base)
            assert isinstance(invoke('scan.py', 'health'), dict)
            invoke('scan.py', 'plans')
            invoke('scan.py', 'jobs')
            for market in ('CN', 'US'):
                data = invoke('review/review.py', 'dashboard', '--market', market, '--day', '2026-12-11')
                assert 'entry' in data and 'rules' in data
            assert 'periods' in invoke('draw.py', 'capabilities')
            print(base.split(':')[0], 'V1 scan, review and drawing clients OK', flush=True)
        args = ('--market', 'CN', '--day', '2026-12-11')
        invoke('review/review.py', 'sync-day', *args, payload=b'{"lesson":"offline","traded":false}')
        assert invoke('review/review.py', 'dashboard', *args)['entry']['lesson'] == 'offline'
        args = ('--symbol', 'US.AAPL', '--period', '5m')
        invoke('draw.py', 'create', *args, '--kind', 'horizontal', '--json', '{"price":123}')
        assert invoke('draw.py', 'list', *args)['objects'][0]['price'] == 123
        print('V1 review PATCH, drawing POST and readback OK', flush=True)
        auth = {'Authorization': 'Bearer ' + scan['token']}
        for context in (None, tls):
            request(context, '/api/v1/health', expected=401)
            request(context, '/api/v1/review/rules?market=CN', headers=auth, expected=403)
            request(context, '/api/drawings/capabilities', headers=auth, expected=401)
        with connect() as db:
            db.execute('UPDATE scan_tokens SET revoked=1 WHERE id=?', (scan['id'],))
        for context in (None, tls):
            request(context, '/api/v1/health', headers=auth, expected=401)
        print('Scope separation, missing and revoked credentials rejected on both transports')


if __name__ == '__main__':
    if not __debug__ or {i for _, i in socket.if_nameindex()} != {'lo'}:
        raise SystemExit('Requires network none and Python assertions')
    os.chdir('/app')
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir='/tmp') as folder:
        run(Path(folder))
