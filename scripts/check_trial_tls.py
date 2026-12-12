"""Run inside the V2 image with --network none, a writable /tmp and no NAS data.

Only the platform's disposable operator is created. No brokerage endpoints are
called. All credentials, databases and certificates expire with this process.
"""
from datetime import datetime, timedelta, timezone
from http.client import HTTPConnection, HTTPSConnection, HTTPException
import gzip
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import tempfile
import time

from websockets.exceptions import InvalidStatus
from websockets.sync.client import connect


HOST = "127.0.0.1"
ORIGIN = "https://127.0.0.1:8443"
LAUNCHER = "/usr/local/bin/nas-market-run"


def certificate(root):
    """Self-signed, one-day fixture using the SDK dependency in python:slim."""
    from Crypto.Hash import SHA256
    from Crypto.PublicKey import RSA
    from Crypto.Signature import pkcs1_15
    from Crypto.Util.asn1 import (DerBitString, DerInteger, DerNull, DerObject,
                                  DerObjectId, DerOctetString, DerSequence, DerSetOf)

    key = RSA.generate(2048)
    now = datetime.now(timezone.utc)
    dates = DerSequence([DerObject(23, (now + offset).strftime("%y%m%d%H%M%SZ").encode())
                         for offset in (timedelta(minutes=-5), timedelta(days=1))])
    algorithm = DerSequence([DerObjectId("1.2.840.113549.1.1.11"), DerNull()])
    common_name = DerSequence([DerObjectId("2.5.4.3"), DerObject(12, b"localhost")])
    name = DerSequence([DerSetOf([common_name])])
    addresses = DerSequence([DerOctetString(socket.inet_aton(HOST), implicit=7)])
    san = DerSequence([DerObjectId("2.5.29.17"), DerOctetString(addresses.encode())])
    body = DerSequence([DerInteger(2, explicit=0), secrets.randbits(128) or 1,
                        algorithm, name, dates, name, key.public_key().export_key("DER"),
                        DerSequence([san], explicit=3)])
    signature = pkcs1_15.new(key).sign(SHA256.new(body.encode()))
    encoded = DerSequence([body, algorithm, DerBitString(signature)]).encode()
    cert, private = root / "cert.pem", root / "key.pem"
    cert.write_text(ssl.DER_cert_to_PEM_cert(encoded), encoding="ascii")
    private.write_bytes(key.export_key(pkcs=8))
    return cert, private


def request(tls, path, method="GET", payload=None, headers=None, expected=200):
    conn = (HTTPSConnection(HOST, 8443, context=tls, timeout=12)
            if tls else HTTPConnection(HOST, 8000, timeout=12))
    try:
        data = None if payload is None else json.dumps(payload).encode()
        conn.request(method, path, data, {"Content-Type": "application/json", **(headers or {})})
        response = conn.getresponse()
        body = response.read()
        if response.status != expected:
            raise RuntimeError(f"{method} {path}: HTTP {response.status}, expected {expected}")
        return body, response.headers
    finally:
        conn.close()


def check_streams(tls, cookie):
    args = "?symbol=US.SPY&period=1m&mode=regular"
    gateway = "wss://127.0.0.1:8443/api/market/stream" + args
    with connect("ws://127.0.0.1:8000/api/stream" + args, proxy=None, open_timeout=10) as ws:
        status = json.loads(ws.recv(timeout=10))
    assert status["type"] == "status" and status["connected"] is False
    for origin in ("https://wrong.invalid", ORIGIN):
        try:
            with connect(gateway, ssl=tls, proxy=None, origin=origin, open_timeout=10,
                         additional_headers={"Cookie": cookie}) as ws:
                assert origin == ORIGIN
                assert json.loads(ws.recv(timeout=10)) == status
        except InvalidStatus as exc:
            assert origin != ORIGIN and exc.response.status_code == 403


def check_gateway(tls, root):
    for version in (ssl.TLSVersion.TLSv1_2, ssl.TLSVersion.TLSv1_3):
        tls.maximum_version = tls.minimum_version = version
        assert json.loads(request(tls, "/health")[0]) == {"ok": True}
    assert request(tls, "/", expected=307)[1]["Location"] == "/trade"
    for path in ("/trade", "/chart"):
        page, headers = request(tls, path)
        assert b'<div id="root">' in page and b'data-market-entry="public"' not in page
        assert headers["Cache-Control"] == "no-store"
        assert headers["X-Frame-Options"] == "DENY"
        assert "frame-ancestors 'none'" in headers["Content-Security-Policy"]
    assets = [p for p in Path("app/static/assets").iterdir() if p.is_file()]
    assert assets
    for asset in assets:
        url = "/assets/" + asset.name
        body, plain = request(tls, url)
        assert body == asset.read_bytes()
        if len(body) >= 4096 and asset.suffix in {".js", ".css", ".wasm"}:
            packed, headers = request(tls, url, headers={"Accept-Encoding": "gzip, deflate"})
            assert headers["Content-Encoding"] == "gzip" and gzip.decompress(packed) == body
            assert headers["Content-Type"] == plain["Content-Type"]
            assert headers["ETag"] != plain["ETag"] and "Accept-Encoding" in headers["Vary"]
            assert len(packed) < len(body)
    print(f"TLS 1.2/1.3, redirect, secure HTML and {len(assets)} assets OK", flush=True)

    def status(cookie=""):
        result, _ = request(tls, "/api/trade/auth", headers={"Cookie": cookie})
        return json.loads(result)

    assert status() == {"authenticated": False, "setup_required": True, "csrf": None}
    password = secrets.token_urlsafe(28)
    code_path = root / "trade" / "setup-code.txt"

    def login(path, **data):
        body, headers = request(tls, path, "POST", {"password": password, **data}, {"Origin": ORIGIN})
        session, raw = json.loads(body), headers["Set-Cookie"]
        assert raw.startswith("__Host-nmt-session=")
        assert all(x in raw.lower() for x in ("secure", "httponly", "samesite=strict", "path=/"))
        cookie = raw.split(";", 1)[0]
        assert session["authenticated"] and session["csrf"]
        assert status(cookie) == {**session, "setup_required": False}
        return {"Cookie": cookie, "Origin": ORIGIN, "X-CSRF-Token": session["csrf"]}

    first = login("/api/trade/setup", setup_code=code_path.read_text().strip())
    assert not code_path.exists()
    auth = login("/api/trade/login")
    assert not status(first["Cookie"])["authenticated"]
    # Unlike the public theme preference, templates require a session and CSRF.
    endpoint = "/api/market/settings/templates"
    fixture = {"value": {"trial": ["MACD", "BBI"]}}
    request(tls, endpoint, headers={"Origin": ORIGIN}, expected=401)
    request(tls, endpoint, "PUT", fixture,
            {"Cookie": auth["Cookie"], "Origin": ORIGIN}, expected=403)
    request(tls, endpoint, "PUT", fixture, auth)
    assert json.loads(request(tls, endpoint, headers=auth)[0]) == fixture
    assert json.loads(request(None, "/api/settings/templates")[0]) == fixture
    print("Temporary operator setup, session rotation, CSRF and HTTPS forwarding OK", flush=True)
    check_streams(tls, auth["Cookie"])
    request(tls, "/api/trade/logout", "POST", {}, auth)
    assert not status(auth["Cookie"])["authenticated"]
    print("Offline WS/WSS parity, foreign-origin refusal and logout OK", flush=True)


def main():
    if not __debug__ or {name for _, name in socket.if_nameindex()} != {"lo"}:
        raise RuntimeError("Use a dedicated --network none container without Python optimization")
    os.chdir("/app")
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir="/tmp") as directory:
        root = Path(directory)
        cert, private = certificate(root)
        tls = ssl.create_default_context(cafile=str(cert))
        env = dict(PATH="/usr/local/bin:/usr/bin:/bin", HOME=directory, TMPDIR=directory,
                   LANG="C.UTF-8", OPENBLAS_NUM_THREADS="1", PYTHONDONTWRITEBYTECODE="1",
                   DB_PATH=str(root / "market.sqlite3"), TRADING_DATA_DIR=str(root / "trade"),
                   TRADING_TLS_CERT=str(cert), TRADING_TLS_KEY=str(private), TRADING_URL=ORIGIN,
                   MARKET_INTERNAL_URL="http://127.0.0.1:8000", MARKET_DATA_PROVIDER="disabled",
                   BROKER_PROVIDER="disabled", OPEND_HOST=HOST, MAX_ACTIVE_STREAMS="0",
                   MARKET_DATA_ROUTES='{"*":{"limit_pool":"disabled"}}')
        with subprocess.Popen([LAUNCHER, "combined"], env=env, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL) as child:
            try:
                deadline = time.monotonic() + 120
                while True:
                    if child.poll() is not None:
                        raise RuntimeError(f"Combined launcher exited early ({child.returncode})")
                    try:
                        request(None, "/api/status")
                        request(tls, "/health")
                        break
                    except (OSError, HTTPException):
                        if time.monotonic() >= deadline:
                            raise
                        time.sleep(0.3)
                subprocess.run([LAUNCHER, "health-combined"], env=env, check=True,
                               timeout=12, capture_output=True)
                check_gateway(tls, root)
            finally:
                if child.poll() is None:
                    child.terminate()
                    if child.wait(timeout=35) != 0:
                        raise RuntimeError("Combined launcher failed to shut down cleanly")
    print("Combined shutdown and temporary data cleanup OK")


if __name__ == "__main__":
    main()
