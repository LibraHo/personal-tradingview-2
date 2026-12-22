"""Read-only HTTP checks against this container's isolated SQLite snapshot."""
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import urllib.error
import urllib.parse
import urllib.request


def get(path):
    with urllib.request.urlopen("http://127.0.0.1:8000" + path, timeout=12) as response:
        assert response.status == 200
        return response.read()


def main():
    date = os.environ["NAS_MARKET_SNAPSHOT_DATE"]
    assert os.environ["BROKER_PROVIDER"] == "disabled"
    assert os.environ["OPEND_HOST"] == "127.0.0.1"
    assert not os.environ.get("OPEND_RSA_FILE")
    from app import native_cache
    assert all((native_cache.read_local, native_cache.write_local, native_cache.job_session))
    db = sqlite3.connect(Path(os.environ["DB_PATH"]).as_uri() + "?mode=ro", uri=True)
    total = db.execute("SELECT count(*) FROM bars").fetchone()[0]
    assert json.loads(get("/api/cache/status"))["total_bars"] == total
    assert b"18443" in get("/")
    assert get("/api/status")
    print("Rust SQLite read/write/job bindings, HTTP and cache total OK", total)
    for market, pattern, period in (("US", "US.%", "1m"), ("CN", "SH.%", "1d")):
        scope = "opend/qfq/" + date
        row = db.execute(
            "SELECT symbol, period, mode FROM bars WHERE scope=? AND symbol LIKE ? "
            "AND period=? AND mode='regular' GROUP BY symbol,period,mode "
            "ORDER BY count(*) DESC,symbol LIMIT 1", (scope, pattern, period)
        ).fetchone()
        assert row, f"{market} has no {period} bars in selected revision"
        expected = db.execute(
            "SELECT time,open,high,low,close,volume FROM bars "
            "WHERE scope=? AND symbol=? AND period=? AND mode=? ORDER BY time DESC LIMIT 20",
            (scope, *row),
        ).fetchall()[::-1]
        params = dict(zip(("symbol", "period", "mode"), row))
        query = urllib.parse.urlencode(dict(params, days=730, limit=20, prefer_cache="true"))
        result = json.loads(get("/api/bars?" + query))
        assert result["series_revision"] == scope and result["stale"]
        actual = [tuple(b[k] for k in ("time", "open", "high", "low", "close", "volume"))
                  for b in result["bars"]]
        assert actual == expected and actual, f"{market} OHLCV mismatch"
        print(market, period, "timestamp/OHLCV OK", len(actual))
    from websockets.sync.client import connect
    with connect("ws://127.0.0.1:8000/api/stream?symbol=US.SPY&period=5m&mode=regular",
                 open_timeout=10, proxy=None) as client:
        status = json.loads(client.recv(timeout=10))
        assert not status.get("connected")
        print("WebSocket handshake and offline status OK")
    # Invalid body and dummy path prevent this check from editing even an unguarded service.
    request = urllib.request.Request("http://127.0.0.1:8000/__snapshot_check__", data=b"")
    try:
        urllib.request.urlopen(request, timeout=5)
    except urllib.error.HTTPError as error:
        assert error.code == 403
    else:
        raise AssertionError("snapshot accepted POST")
    assets = Path("app/static/assets")
    files = [p for p in assets.rglob("*") if p.is_file()]
    assert files
    for path in files:
        actual = get("/" + path.relative_to(assets.parent).as_posix())
        assert hashlib.sha256(actual).digest() == hashlib.sha256(path.read_bytes()).digest()
    print("write guard and static assets OK", len(files))


if __name__ == "__main__":
    main()
