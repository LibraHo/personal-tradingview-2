"""Compare the production Rust chart listener with the frozen V1 HTTP app on one SQLite fixture."""
import argparse
import json
import math
import os
from pathlib import Path
import random
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

import httpx
from fastapi.testclient import TestClient

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'native/launcher/target/release/nas-market-run'
HEADERS = ('content-type', 'content-length', 'cache-control')


def check(reference):
    sys.path.insert(0, str(reference.resolve()))
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        db_path = root / 'market.sqlite3'
        os.environ.update(DB_PATH=str(db_path), TRADING_DATA_DIR=str(root/'trade'),
                          MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled', MARKET_DATA_ROUTES='{}',
                          TRUSTED_USER_HEADER='X-Cloud-Operator', DEFAULT_SYMBOLS='US.SPY,,SH.600000',
                          TRADING_URL='https://[::1]:9443/path', PUBLIC_TRADING_URL='https://ExAmple.test:443/')
        from app import main as original
        assert Path(original.__file__).resolve().is_relative_to(reference.resolve())
        original.STATIC = ROOT / 'app/static'
        trusted = {'X-Cloud-Operator': 'fixture'}
        with (subprocess.Popen([BINARY, 'chart'], cwd=ROOT,
                               env={**os.environ, 'PATH': str(Path(sys.executable).parent)+os.pathsep+os.environ['PATH']})
              as child, httpx.Client(base_url='http://127.0.0.1:8000', trust_env=False, timeout=5) as new):
            try:
                deadline = time.monotonic() + 30
                while True:
                    if child.poll() is not None:
                        raise RuntimeError(f'chart exited before readiness: {child.returncode}')
                    try:
                        if new.get('/api/status', headers=trusted).status_code == 200:
                            break
                    except httpx.NetworkError:
                        pass
                    if time.monotonic() > deadline:
                        raise TimeoutError('chart readiness')
                    time.sleep(.1)
                old = TestClient(original.app, raise_server_exceptions=False)
                comparisons = 0

                def compare(path, headers=trusted):
                    nonlocal comparisons
                    a, b = old.get(path, headers=headers), new.get(path, headers=headers)
                    assert b.status_code == a.status_code, (path, a.status_code, b.status_code)
                    assert b.content == a.content, (path, len(a.content), len(b.content))
                    for name in HEADERS:
                        assert a.headers.get(name) == b.headers.get(name), (path, name, a.headers, b.headers)
                    comparisons += 1

                for route in ['/', '/chart?symbol=US.SPY', '/trade', '/api/settings/theme',
                              '/api/settings/workspace','/api/settings/templates','/api/settings/depth-US.BRK.A']:
                    for identity in ({}, trusted):
                        compare(route, identity)

                # Include JSON from older SQLite writers, duplicate keys, non-UTF-8 blobs and
                # binary64 values on both sides of Python's fixed/scientific display boundaries.
                rng = random.Random(512)
                values = [struct.unpack('>d',rng.getrandbits(64).to_bytes(8,'big'))[0] for _ in range(10000)]
                numbers = [n for n in values if math.isfinite(n)]
                cases = [
                    'null', 'true', '[]', '{}', '"light"', '[1.25e00,-0,-0.0,1e15,1e16,0.00001,0.0001]',
                    '{"b":1,"a":9,"b":3,"nested":{"_sa_internal":"x","_safe":"y","public":true}}',
                    json.dumps(['换行\n😀', 'a\tb', 2**500, -(2**128), {'$serde_json::private::Number':'42'}]),
                    json.dumps(numbers), json.dumps({'unicode':'工作区'}).encode('utf-16'), b'{"old":3}',
                ]
                with sqlite3.connect(db_path) as db:
                    for raw in cases:
                        for key in ['theme','templates','depth-US.AAPL','workspace']:
                            db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)', (key,raw))
                        db.commit()
                        for key in ['theme','templates','depth-US.AAPL','workspace']:
                            compare('/api/settings/'+key)
                    # The unchanged-drawings response uses revision only, even for corrupt workspace JSON.
                    db.execute("INSERT OR REPLACE INTO settings VALUES('workspace','broken')")
                    db.execute("INSERT OR REPLACE INTO settings VALUES('drawing_revision','+0007')")
                    db.commit()
                    compare('/api/settings/workspace?drawings_only=true&since=7')
                    db.execute("INSERT OR REPLACE INTO settings VALUES('workspace','{}')")
                    db.commit()
                for path in ('workspace','theme','templates','other','depth-US.1','depth-US.BRK.A'):
                    for query in ('', '?drawings_only=on&since=7', '?drawings_only=f&since=-1',
                                  '?since=1.0','?since=2_000','?since=invalid','?drawings_only=bad',
                                  '?since=7&since=&drawings_only=bad','?since=oops&since=7',
                                  '?since=999999999999999999999999','?drawings_only=T&since=0','?unknown=a%2Bb'):
                        compare('/api/settings/'+path+query)
                old.close()
                print(f'{comparisons} frozen V1 HTTP responses matched, including {len(numbers)} binary64 values per setting')
            finally:
                if child.poll() is None:
                    child.terminate()
                    if child.wait(timeout=30):
                        raise RuntimeError('chart did not shut down gracefully')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', default=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'),
                        type=Path)
    args = parser.parse_args()
    if not args.reference:
        parser.error('provide the frozen V1 checkout')
    check(args.reference)
