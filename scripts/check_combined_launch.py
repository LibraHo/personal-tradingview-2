"""Start both real HTTP entry points with ephemeral storage, TLS and disabled providers."""
import argparse
import asyncio
import json
from http.client import HTTPSConnection
import os
from pathlib import Path
import sqlite3
import ssl
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import HTTPSHandler, ProxyHandler, Request, build_opener
from websockets.legacy.client import connect


def certificate(root, kind):
    key, cert = root/'key.pem', root/'cert.pem'
    if kind == 'ec':
        subprocess.run(['openssl','ecparam','-genkey','-noout','-name','prime256v1','-out',str(key)],
                       check=True,capture_output=True)
        create = ['-key',str(key)]
    else:
        create = ['-newkey','rsa:2048','-nodes','-keyout',str(key)]
    subprocess.run(['openssl','req','-x509','-new',*create,'-days','1','-subj','/CN=localhost',
                    '-addext','subjectAltName=IP:127.0.0.1','-out',str(cert)],check=True,capture_output=True)
    if kind == 'rsa':
        original = root/'initial.pem'
        key.rename(original)
        subprocess.run(['openssl','pkey','-in',str(original),'-traditional','-out',str(key)],
                       check=True,capture_output=True)
    return key,cert


async def compare_streams(tls, cookie):
    query = '?symbol=US.SPY&period=1m&mode=regular'
    async with connect('ws://127.0.0.1:8000/api/stream'+query,open_timeout=3) as chart:
        status = json.loads(await asyncio.wait_for(chart.recv(),5))
    assert status['type']=='status' and status['connected'] is False, status
    async with connect('wss://127.0.0.1:8443/api/market/stream'+query,ssl=tls,
                       origin='https://127.0.0.1:8443',extra_headers={'Cookie':cookie},open_timeout=3) as gateway:
        assert json.loads(await asyncio.wait_for(gateway.recv(),5)) == status


def check(launcher, kind, *, force_protocol=True):
    with tempfile.TemporaryDirectory() as storage:
        root = Path(storage)
        key, cert = certificate(root, kind)
        tls = ssl.create_default_context(cafile=str(cert))
        if force_protocol and kind == 'rsa':
            tls.minimum_version = tls.maximum_version = ssl.TLSVersion.TLSv1_2
        if force_protocol and kind == 'ec':
            tls.minimum_version = ssl.TLSVersion.TLSv1_3
        http = build_opener(ProxyHandler({}), HTTPSHandler(context=tls))
        def get(url):
            with http.open(url,timeout=2) as response:
                return response.read()
        env = {**os.environ,'DB_PATH':str(root/'market.sqlite3'),'TRADING_DATA_DIR':str(root/'trade'),
               'TRADING_TLS_KEY':str(key),'TRADING_TLS_CERT':str(cert),'MARKET_DATA_PROVIDER':'disabled',
               'TRUSTED_USER_HEADER':'', 'TRADING_URL':'https://Example.TEST:443/discard',
               'BROKER_PROVIDER':'disabled','MARKET_DATA_ROUTES':'{}','MARKET_INTERNAL_URL':'http://127.0.0.1:8000'}
        chart = 'http://127.0.0.1:8000'
        trade = 'https://127.0.0.1:8443'
        with subprocess.Popen([launcher,'combined'],env=env) as child:
            try:
                deadline=time.monotonic()+30
                while True:
                    if child.poll() is not None:
                        raise RuntimeError(f'launcher stopped before readiness, exit {child.returncode}')
                    try:
                        get(chart+'/api/status')
                        assert json.loads(get(trade+'/health')) == {'ok':True}
                        break
                    except (URLError,TimeoutError):
                        if time.monotonic() >= deadline: raise
                        time.sleep(.1)
                # Compare direct TLS responses with the private worker's security headers.
                conn = HTTPSConnection('127.0.0.1',8443,context=tls,timeout=3)
                try:
                    policy = None
                    for route,expected,content in (('/api/trade/auth',200,None),('/health',200,b'{"ok":true}'),('/',307,b'')):
                        conn.request('GET',route)
                        response = conn.getresponse()
                        data = response.read()
                        assert response.status==expected and (content is None or data==content)
                        headers = tuple(response.getheader(k) for k in ('Cache-Control','X-Content-Type-Options',
                                        'X-Frame-Options','Referrer-Policy','Content-Security-Policy'))
                        if policy is None:
                            policy=headers
                            assert headers[:4]==('no-store','nosniff','DENY','no-referrer') and 'frame-ancestors' in headers[4]
                        else:
                            assert headers==policy
                        if route=='/':
                            assert response.getheader('Location')=='/trade'
                    # A client using Expect waits for admission before uploading.
                    conn.request('GET','/health',headers={'Content-Length':'32769','Expect':'100-continue'})
                    response=conn.getresponse()
                    assert response.status==413 and json.loads(response.read())=={'detail':'请求过大'}
                finally:
                    conn.close()
                entry = get(chart+'/')
                assert b'data-market-entry="public" data-lan-origin="https://example.test"' in entry
                for path in ('/chart?symbol=US.SPY', '/trade', '/arbitrary-frontend-route'):
                    with http.open(chart+path,timeout=2) as page:
                        assert page.read() == entry
                        assert page.headers['Cache-Control'] == 'no-store, max-age=0'
                # Compare the normal Rust route with the ASGI query-validation path.
                for value in (None, '"dark"', '"light"', '{"custom":[1.2500, "中文"]}'):
                    if value is not None:
                        with sqlite3.connect(root/'market.sqlite3') as db:
                            db.execute("INSERT OR REPLACE INTO settings VALUES('theme',?)",(value,))
                    for query in ('','?since=1.0'):
                        with http.open(chart+'/api/settings/theme'+query,timeout=2) as theme:
                            assert theme.headers['Cache-Control'] == 'no-store'
                            assert json.load(theme) == {'value': json.loads(value) if value else None}
                try:
                    get(chart+'/api/settings/theme?since=invalid')
                except HTTPError as e:
                    assert e.code == 422
                else:
                    raise AssertionError('invalid query accepted')
                assert b'<div id="root">' in get(trade+'/trade')
                assert json.loads(get(trade+'/api/trade/auth')) == {'authenticated':False,'setup_required':True,'csrf':None}
                try:
                    get(trade+'/api/trade/accounts')
                except HTTPError as e:
                    assert e.code==401
                else:
                    raise AssertionError('unauthenticated accounts request was accepted')
                # Exercise the platform login in a temporary volume. No trading account is connected.
                body = json.dumps({'password':'offline-test-password','setup_code':(root/'trade/setup-code.txt').read_text()})
                request = Request(trade+'/api/trade/setup',data=body.encode(),
                                  headers={'Origin':trade,'Content-Type':'application/json'})
                with http.open(request,timeout=5) as response:
                    cookie = response.headers['Set-Cookie'].split(';',1)[0]
                    session = json.load(response)
                    assert session['authenticated']
                def status(cookie):
                    req = Request(trade+'/api/trade/auth',headers={'Cookie':cookie})
                    with http.open(req, timeout=3) as res:
                        return json.load(res)
                assert status(cookie)=={'setup_required':False,'authenticated':True,'csrf':session['csrf']}
                asyncio.run(compare_streams(tls,cookie))
                login = Request(trade+'/api/trade/login',data=json.dumps({'password':'offline-test-password'}).encode(),
                                headers={'Origin':trade,'Content-Type':'application/json'})
                with http.open(login,timeout=5) as response:
                    newer = response.headers['Set-Cookie'].split(';',1)[0]
                    second = json.load(response)
                assert status(cookie)=={'setup_required':False,'authenticated':False,'csrf':None}
                assert status(newer)['csrf']==second['csrf']
                for csrf,expected in ((session['csrf'],403),(second['csrf'],200)):
                    logout = Request(trade+'/api/trade/logout',data=b'{}',headers={
                        'Cookie':newer,'Origin':trade,'X-CSRF-Token':csrf,'Content-Type':'application/json'})
                    try:
                        with http.open(logout,timeout=5) as result:
                            assert result.status==expected
                    except HTTPError as e:
                        assert e.code==expected
                assert status(newer)=={'setup_required':False,'authenticated':False,'csrf':None}
            finally:
                if child.poll() is None:
                    child.terminate()
                    if child.wait(timeout=32) != 0:
                        raise RuntimeError(f'launcher did not stop gracefully, exit {child.returncode}')
        print(f'{kind}: HTTP and TLS pages, platform login, WS and WSS feeds matched; both workers stopped')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--launcher',default='nas-market-run')
    launcher = parser.parse_args().launcher
    for kind in ('pkcs8','rsa','ec'):
        check(launcher,kind)
