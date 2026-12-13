"""Test private chart and journal restoration on a disposable offline NAS volume.

Requires --network none, read-only /snapshot/market.sqlite3, tmpfs /tmp.
No broker, order, account, notification or external provider is contacted.
"""
from contextlib import closing, contextmanager
from pathlib import Path
import json
import os
import secrets
import socket
import sqlite3
import ssl
import subprocess
import tempfile
import time

from check_trial_tls import certificate, request, LAUNCHER, ORIGIN, HTTPException


def copy_records(path):
    # Restrict the import to workspace, ledger and journal records. Exclude
    # credentials, broker configuration, subscriptions and pending jobs.
    with closing(sqlite3.connect(path, uri=True)) as db:
        db.execute("ATTACH 'file:/snapshot/market.sqlite3?immutable=1' AS old")
        names = {r[0] for r in db.execute("SELECT name FROM old.sqlite_master WHERE type='table'")}
        tables = ('settings', 'review_rules', 'review_days', 'review_weeks', 'review_ledger_refs',
                  'ledger_plans', 'ledger_fills', 'ledger_cancelled', 'ledger_plan_daily',
                  'ledger_plan_daily_status', 'ledger_plan_bars')
        for name in tables:
            if name not in names:
                continue
            sql = db.execute("SELECT sql FROM old.sqlite_master WHERE type='table' AND name=?",
                             (name,)).fetchone()[0]
            db.execute(sql)
            where = " WHERE key IN ('workspace','drawing_revision','templates')" if name == 'settings' else ''
            db.execute(f"INSERT INTO main.{name} SELECT * FROM old.{name}" + where)
            assert not db.execute(f"SELECT * FROM old.{name}{where} EXCEPT SELECT * FROM main.{name}").fetchone()
        db.commit()
        return json.loads(db.execute("SELECT value FROM main.settings WHERE key='workspace'").fetchone()[0])


@contextmanager
def gateway(root, tls, env, password, first):
    with subprocess.Popen([LAUNCHER, "combined"], env=env, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL) as child:
        try:
            deadline = time.monotonic() + 100
            while child.poll() is None and time.monotonic() < deadline:
                try:
                    request(tls, "/health")
                    request(None, "/api/status")
                    break
                except (OSError, HTTPException):
                    time.sleep(.3)
            else:
                raise RuntimeError('Launcher did not become healthy')
            headers = {"Origin": ORIGIN}
            payload = {"password": password}
            if first:
                payload["setup_code"] = (root / "trade/setup-code.txt").read_text().strip()
            route = "/api/trade/setup" if first else "/api/trade/login"
            body, h = request(tls, route, "POST", payload, headers)
            headers.update({"Cookie": h['Set-Cookie'].split(';', 1)[0], "X-CSRF-Token": json.loads(body)['csrf']})

            def call(path, method="GET", data=None, expected=200, *, service='market', extra=None):
                if service not in ('market', 'trade'):
                    raise ValueError('Unknown gateway service')
                response = request(tls, f"/api/{service}/" + path, method, data,
                                   {**headers, **(extra or {})}, expected)[0]
                if expected in (200, 202):
                    return json.loads(response)

            yield call
            request(tls, "/api/trade/logout", "POST", {}, headers)
        finally:
            if child.poll() is None:
                child.terminate()
                assert child.wait(timeout=35) == 0


def run(root):
    path = root / 'market.sqlite3'
    original = copy_records(path)
    cert, key = certificate(root)
    tls = ssl.create_default_context(cafile=str(cert))
    password, token = secrets.token_urlsafe(28), secrets.token_urlsafe(32)
    env = dict(PATH="/usr/local/bin:/usr/bin:/bin", HOME=str(root), TMPDIR=str(root),
               LANG="C.UTF-8", OPENBLAS_NUM_THREADS="1", PYTHONDONTWRITEBYTECODE="1",
               DB_PATH=str(path), TRADING_DATA_DIR=str(root / 'trade'),
               TRADING_TLS_CERT=str(cert), TRADING_TLS_KEY=str(key), TRADING_URL=ORIGIN,
               MARKET_INTERNAL_URL="http://127.0.0.1:8000", MARKET_DATA_PROVIDER="disabled",
               BROKER_PROVIDER="disabled", OPEND_HOST="127.0.0.1", MAX_ACTIVE_STREAMS="0",
               NAS_MARKET_QUOTE_TRIAL="1", DRAWING_API_TOKEN=token,
               MARKET_DATA_ROUTES='{"*":{"limit_pool":"disabled"}}')
    markets = {'CN': 'SH.600000', 'US': 'US.AAPL'}
    auth = {"Authorization": "Bearer " + token}
    workspace = "settings/workspace"
    drawings = "/api/drawings/objects"
    plans = {}
    entries = {}
    with gateway(root, tls, env, password, True) as call:
        initial = call(workspace)
        assert initial['value'] == original
        print("Saved workspace equals snapshot", flush=True)
        for market, symbol in markets.items():
            for kind in ('horizontal', 'trend', 'fib'):
                obj = dict(symbol=symbol, period='5m', kind=kind,
                           id='trial-' + market + '-' + kind, timeframeScope='all')
                if kind == 'horizontal':
                    obj['price'] = 123
                else:
                    obj['points'] = [dict(time=1700000000, price=121), dict(time=1700000300, price=123)]
                request(tls, drawings, "POST", obj, auth, 201)
        stale = call(workspace, 'PUT', initial)
        assert stale['drawings_conflict']
        fresh = call(workspace)
        for market in markets:
            pref = fresh['value']['markets'][market]
            pref['layout'] = 2 if pref['layout'] != 2 else 1
        saved = call(workspace, 'PUT', fresh)
        assert not saved['drawings_conflict']
        assert saved['value'] == fresh['value']
        print("Drawing conflict protection and layout update OK", flush=True)
        for market, symbol in markets.items():
            book = call("review/ledger/book?market=" + market)
            assert all(isinstance(book[field], list) for field in ('plans', 'fills'))
            for name in ('plans', 'fills'):
                if book[name]:
                    ident = book[name][0]['id']
                    detail = call(f"review/ledger/{name}/{ident}?market={market}")
                    assert detail['id'] == ident
            # Journal plans are local notes, never orders. No broker API is called.
            plan = dict(symbol=symbol, period='15m', side='BUY', trigger='offline',
                        size='fixture', stop=10, request_id=secrets.token_hex(12))
            url = "review/ledger/plans?market=" + market
            plans[market] = call(url, 'POST', plan)['id']
            assert call(url, 'POST', plan)['id'] == plans[market]
            day = '2026-12-11'
            dashboard = f"review/dashboard?market={market}&day={day}"
            previous = call(dashboard)['entry'] or {}
            record = dict(revision=previous.get('revision', 0), traded=False, lesson='offline-' + market)
            url = f"review/days/{day}?market={market}"
            entries[market] = call(url, 'PUT', record)
            call(url, 'PUT', record, 409)
        print("Both markets: ledger, plan idempotency and journal conflict OK", flush=True)
    with gateway(root, tls, env, password, False) as call:
        restored = call(workspace)
        assert restored['value'] == saved['value']
        assert restored['drawing_revision'] == saved['drawing_revision']
        for market, symbol in markets.items():
            for field in ('groups', 'tiles', 'indicators'):
                assert restored['value']['markets'][market].get(field) == original['markets'][market].get(field)
            items = json.loads(request(tls, drawings + '?symbol=' + symbol + '&period=15m', headers=auth)[0])
            ids = {row['id'] for row in items['objects']}
            assert all('trial-' + market + '-' + kind in ids for kind in ('horizontal', 'trend', 'fib'))
            detail = call(f"review/ledger/plans/{plans[market]}?market={market}")
            assert detail['symbol'] == symbol and len(detail['history']) == 1
            entry = call(f"review/dashboard?market={market}&day=2026-12-11")['entry']
            assert entry['lesson'] == 'offline-' + market and entry['revision'] == entries[market]['revision']
    with closing(sqlite3.connect(path)) as db:
        assert db.execute('PRAGMA quick_check').fetchall() == [('ok',)]
    print("Restart, login, watchlists, layout, indicators, 6 cross-period drawings, plans and journals OK")


if __name__ == '__main__':
    if not __debug__ or {i for _, i in socket.if_nameindex()} != {'lo'}:
        raise SystemExit("Requires network none and Python assertions")
    os.chdir('/app')
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir='/tmp') as folder:
        run(Path(folder))
