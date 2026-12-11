"""Exercise the browser's history endpoint against an ephemeral, seeded market database."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch


def check(source, binary):
    sys.path.insert(0, str(source.resolve()))
    from fastapi.testclient import TestClient
    from app import main as market

    market.init_db()
    key = ('US.SNDK', '5m', 'all')
    today = int(time.time()) // 86400 * 86400
    stamps = [today - 86400 + offset * 300 for offset in range(5)]
    market.save_bars(key, [dict(time=stamp, open=10., high=12., low=9., close=11.,
                                volume=100., turnover=None, fields={'sample': i})
                           for i, stamp in enumerate(stamps)])
    client = TestClient(market.app)
    query = dict(symbol=key[0], period=key[1], mode=key[2], prefer_cache='true', limit=3)
    def read():
        return client.get('/api/bars', params=query).raise_for_status().json()

    expected = read()
    assert [bar['time'] for bar in expected['bars']] == stamps[-3:]
    assert [bar['fields']['sample'] for bar in expected['bars']] == [2, 3, 4]
    assert expected['source'] == 'nas_cache'
    if binary:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        child = subprocess.Popen([str(binary.resolve())], env={**os.environ, 'NAS_MARKET_CACHE_PORT': str(port)})
        try:
            for _ in range(100):
                if child.poll() is not None:
                    raise RuntimeError('Rust cache process exited')
                try:
                    with socket.create_connection(('127.0.0.1', port), timeout=.2):
                        break
                except OSError:
                    time.sleep(.05)
            else:
                raise RuntimeError('Rust cache process did not start')
            with patch.object(market.native_cache, 'PORT', str(port)):
                with patch.object(market, '_read_cached_bars', side_effect=AssertionError('unexpected fallback')):
                    assert read() == expected
                child.terminate()
                child.wait(timeout=5)
                assert read() == expected
        finally:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=5)
    client.close()
    print(hashlib.sha256(json.dumps(expected, sort_keys=True).encode()).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument('--rust-reader', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        os.environ.update(DB_PATH=f'{tmp}/market.sqlite3', MARKET_DATA_PROVIDER='disabled',
                          MARKET_DATA_ADJUSTMENT='none', BROKER_PROVIDER='disabled', MARKET_DATA_ROUTES='{}')
        os.environ.pop('NAS_MARKET_CACHE_PORT', None)
        check(args.source, args.rust_reader)
