"""Start both real HTTP entry points with ephemeral storage, TLS and disabled providers."""
import argparse
import asyncio
import json
import re
from http.client import HTTPSConnection
import os
from pathlib import Path
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import HTTPSHandler, ProxyHandler, Request, build_opener
from websockets.exceptions import InvalidStatusCode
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


async def refused_stream(tls, cookie, origin):
    try:
        async with connect('wss://127.0.0.1:8443/api/market/stream',ssl=tls,open_timeout=3,
                           origin=origin,extra_headers={'Cookie':cookie}):
            raise AssertionError('market stream accepted an unauthorized operator')
    except InvalidStatusCode as error:
        assert error.status_code == 403
        assert error.headers.get('content-length') == '0'


async def compare_streams(tls, cookie):
    query = '?symbol=US.SPY&period=1m&mode=regular'
    async with connect('ws://127.0.0.1:8000/api/stream'+query,open_timeout=3) as chart:
        status = json.loads(await asyncio.wait_for(chart.recv(),5))
    assert status['type']=='status' and status['connected'] is False, status
    async with connect('wss://127.0.0.1:8443/api/market/stream'+query,ssl=tls,
                       origin='https://127.0.0.1:8443',extra_headers={'Cookie':cookie},open_timeout=3) as gateway:
        assert json.loads(await asyncio.wait_for(gateway.recv(),5)) == status


async def check_static_assets(http, chart, trade):
    """Compare installed browser bytes and file headers with the original ASGI handlers."""
    from starlette.responses import FileResponse
    from starlette.staticfiles import StaticFiles
    # The same check runs from the repository and from the installed container.
    directory = Path.cwd() / 'app' / 'static'
    assets = StaticFiles(directory=directory / 'assets')
    selected = ('content-type', 'content-length', 'accept-ranges', 'content-range', 'last-modified', 'etag')
    count = 0

    async def compare(file, method='GET', headers=None):
        nonlocal count
        headers = headers or {}
        asset = file.parent.name == 'assets'
        scope = {'type':'http', 'method':method, 'path':'/' + file.name, 'root_path':'',
                 'headers':[(k.lower().encode(), v.encode()) for k, v in headers.items()]}
        events = []
        async def send(event):
            events.append(event)
        handler = await assets.get_response(file.name, scope) if asset else FileResponse(file)
        await handler(scope, None, send)
        expected = {k.decode():v.decode() for k,v in events[0]['headers']}
        body = b''.join(e.get('body', b'') for e in events[1:])
        url = '/assets/' + file.name if asset else '/trade'
        for base in ((chart, trade) if asset else (trade,)):
            try:
                result = http.open(Request(base+url, method=method, headers=headers), timeout=5)
            except HTTPError as error:
                result = error
            with result:
                normalized = {k:result.headers.get(k) for k in selected}
                original = {k:expected.get(k) for k in selected}
                actual = result.read()
                if (kind := original.get('content-range')) and kind.startswith('multipart/'):
                    assert re.fullmatch('multipart/byteranges; boundary=[0-9a-f]{26}', normalized['content-range'])
                    other = normalized['content-range'].split('=')[1]
                    actual = actual.replace(other.encode(), kind.split('=')[1].encode())
                    normalized['content-range'] = kind
                    # Starlette 0.46 advertises one byte less than it sends for multipart.
                    # Require the complete original payload and a correct HTTP/1 content length.
                    assert abs(int(original['content-length']) - len(body)) <= 1
                    original['content-length'] = str(len(body))
                assert result.status == events[0]['status'], (url,method,headers,result.status)
                assert original == normalized, (url,method,headers,original,normalized)
                assert actual == (b'' if method=='HEAD' else body), (url,method,headers)
                count += 1
        return expected

    for file in sorted((directory / 'assets').iterdir()):
        if file.is_file():
            await compare(file)
            await compare(file,'HEAD')
    file = next((directory / 'assets').glob('*.wasm'))
    baseline = await compare(file)
    for extra in [{'If-None-Match':'W/' + baseline['etag']},
                  {'If-Modified-Since':baseline['last-modified']}, {'Range':'bytes=2-37'},
                  {'Range':'bytes=4-'}, {'Range':'bytes=-8'}, {'Range':'bytes=0-1,5-8'},
                  {'Range':'bytes=6-8,1-6'}, {'Range':'bad'}, {'Range':'items=1-4'},
                  {'Range':'bytes=-'}, {'Range':'bytes=6-2'}, {'Range':'bytes=999999999999-'},
                  {'Range':'bytes=9-12','If-Range':baseline['etag']},
                  {'Range':'bytes=9-12','If-Range':'"old"'}]:
        await compare(file, headers=extra)
    await compare(file,'HEAD',{'Range':'bytes=0-4'})
    await compare(directory/'index.html')
    await compare(directory/'index.html',headers={'If-None-Match':baseline['etag']})
    print(f'{count} browser file responses matched the installed ASGI contract')


def check_market_gateway(http, chart, trade, cookie, csrf):
    def fetch(url, method, body, headers):
        query = Request(url, method=method, data=json.dumps(body).encode() if body is not None else None,
                        headers={'Content-Type':'application/json', **headers})
        try:
            response = http.open(query,timeout=8)
        except HTTPError as error:
            response = error
        with response:
            return response.status, response.read(), response.headers

    count = 0
    for group, suffix, method, body in [
            ('market','settings/theme','GET',None), ('market','settings/theme','PUT',{'value':'dark'}),
            ('market','settings/theme','GET',None), ('market','settings/templates','GET',None),
            ('market','settings/templates','PUT',{'value':{'工作区':[1,2]}}),
            ('market','settings/workspace','GET',None), ('market','scanner/plans','GET',None),
            ('market','scanner/plans/'+'a'*32,'GET',None), ('market','scanner/jobs?limit=100','GET',None),
            ('market','scanner/events?limit=0','GET',None), ('market','scanner/watchlists?market=US','GET',None),
            ('market','scanner/scope-preview','POST',{'scope':{'kind':'symbols','symbols':['US.AAPL']}}),
            ('v1','plans','GET',None), ('v1','events?after=0','GET',None),
            ('v1','requests/missing','GET',None), ('v1','scope-preview','POST',{'scope':{'kind':'all'}})]:
        prefix = '/api/' if group == 'market' else '/api/v1/'
        for auth in ([{}, {'Authorization':'Bearer synthetic-invalid'}] if group=='v1' else [{}]):
            direct = fetch(chart+prefix+suffix,method,body,auth)
            forwarded = fetch(trade+'/api/'+group+'/'+suffix,method,body,
                              {'Cookie':cookie,'X-CSRF-Token':csrf,'Origin':trade, **auth})
            assert forwarded[:2]==direct[:2], (group,suffix,method,forwarded[:2],direct[:2])
            assert forwarded[2]['content-type']=='application/json'
            assert forwarded[2]['cache-control']=='no-store'
            assert 'www-authenticate' not in forwarded[2]
            count += 1
    for headers, expected in [({},401), ({'Cookie':cookie},403),
                 ({'Cookie':cookie,'X-CSRF-Token':csrf,'Origin':'https://foreign.test'},403)]:
        actual=fetch(trade+'/api/market/scanner/scope-preview','POST',{'scope':{'kind':'all'}},
                     {'Origin':trade,**headers})
        assert actual[0]==expected, (actual[0],expected)
        count += 1
    blocked=fetch(trade+'/api/market/scanner/plans/missing','GET',None,{'Cookie':cookie})
    assert blocked[:2]==(404,'{"detail":"行情接口不存在"}'.encode())
    print(f'{count+1} HTTPS market gateway responses matched')


def check_inventory(http, chart, trade, cookie, env):
    # Render the original handlers independently in the installed Python version.
    program = """
from app.main import app as market
from app.trade_api import app as secure
from nasmarket_scan_native import scoped_inventory
from fastapi.encoders import jsonable_encoder
from starlette.responses import JSONResponse
import sys
sys.stdout.buffer.write(JSONResponse(jsonable_encoder(scoped_inventory(secure, market.openapi))).body)
"""
    output = subprocess.check_output([sys.executable,'-c',program], env=env, timeout=45)
    with http.open(Request(trade+'/api/trade/api-management/inventory',headers={'Cookie':cookie}),timeout=15) as reply:
        actual = reply.read()
        assert reply.headers['cache-control']=='no-store'
    assert actual == output, 'operator API inventory differs in content, order or encoding'
    inventory = json.loads(actual)
    with http.open(chart+'/openapi.json',timeout=10) as schema:
        assert json.load(schema)==inventory['schemas']['market']
    with http.open(Request(chart+'/openapi.json',method='HEAD'),timeout=10) as schema:
        assert schema.status==200 and not schema.read()
    assert inventory['errors']==[] and len(inventory['websockets'])==2
    print(f"{len(inventory['items'])} installed API operations matched the original inventory")


def check_analysis_gateway(http, chart, trade, cookie, csrf):
    """Exercise both job registries with AI and all providers disabled."""
    public = chart + '/api/market-analysis'
    secure = trade + '/api/trade/market-analysis'
    auth = {'Cookie': cookie, 'Origin': trade, 'X-CSRF-Token': csrf}
    chart_body = {'symbol': 'US.SPY', 'period': '1d'}

    def call(url, status, headers=None, body=None):
        req = Request(url, data=None if body is None else json.dumps(body).encode(),
                      headers={'Content-Type': 'application/json', **(headers or {})})
        try:
            res = http.open(req, timeout=5)
        except HTTPError as error:
            res = error
        with res:
            assert res.code == status, (url, res.code, status)
            if status == 200 or headers == auth:
                assert res.headers['Cache-Control'] == 'no-store'
            return json.load(res)

    call(secure + '/jobs', 403, body=chart_body)
    call(secure + '/jobs', 401, {'Origin': trade}, chart_body)
    call(secure + '/jobs', 403, {'Cookie': cookie, 'Origin': trade}, chart_body)
    failure = call(secure, 409, auth, chart_body)
    assert 'AI' in failure['detail']
    for prefix, headers, other, other_headers in [(public, {}, secure, auth), (secure, auth, public, {})]:
        key = call(prefix + '/jobs', 202, headers, chart_body)['id']
        call(other + '/jobs/' + key, 404, other_headers)
        for _ in range(50):
            outcome = call(prefix + '/jobs/' + key, 200, headers)
            if outcome['state'] != 'running':
                break
            time.sleep(.02)
        assert outcome == {'state': 'failed', 'message': failure['detail']}
    print('Analysis job isolation, CSRF, error mapping and polling matched')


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
               'OPENCLAW_BASE_URL':'', 'OPENCLAW_GATEWAY_TOKEN':'',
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
                if kind == 'pkcs8':
                    asyncio.run(check_static_assets(http, chart, trade))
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
                for check_mode in ('health-chart','health-combined'):
                    subprocess.run([launcher,check_mode],env={**env,'HTTP_PROXY':'http://127.0.0.1:1','HTTPS_PROXY':'http://127.0.0.1:1'},
                                   timeout=8,check=True)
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
                if kind == 'pkcs8':
                    check_analysis_gateway(http,chart,trade,cookie,session['csrf'])
                    check_market_gateway(http,chart,trade,cookie,session['csrf'])
                    check_inventory(http,chart,trade,cookie,{**env,'TRADING_DATA_DIR':str(root/'schema-reference')})
                asyncio.run(compare_streams(tls,cookie))
                login = Request(trade+'/api/trade/login',data=json.dumps({'password':'offline-test-password'}).encode(),
                                headers={'Origin':trade,'Content-Type':'application/json'})
                with http.open(login,timeout=5) as response:
                    newer = response.headers['Set-Cookie'].split(';',1)[0]
                    second = json.load(response)
                for bad_cookie,origin in [(cookie,trade), (newer,None), (newer,'https://other.test')]:
                    asyncio.run(refused_stream(tls,bad_cookie,origin))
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
