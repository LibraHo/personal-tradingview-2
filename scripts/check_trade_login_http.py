"""Replay the V1 platform login contract against the production Rust TLS listener."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import time

import httpx
from fastapi.testclient import TestClient
from check_combined_launch import certificate


def compare_operator_tokens(client, database, origin, cookie, csrf):
    path='/api/trade/api-management/tokens'
    headers={'Origin':origin,'Cookie':cookie,'X-CSRF-Token':csrf}
    outputs=[]
    def fetch(method,suffix='',data=None,override=None):
        client.cookies.clear()
        res=client.request(method,path+suffix,headers={**headers,**(override or {})},json=data)
        return res.status_code,res.json(),res.headers.get('cache-control')
    def record(method,suffix='',data=None,override=None):
        outputs.append((path, *fetch(method,suffix,data,override)))

    with sqlite3.connect(database) as db:
        db.execute('CREATE TABLE IF NOT EXISTS scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0)')
        db.executemany('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,?,?)',[
            ('first','test-digest-a','旧记录','["read","read"]',200.25,0),
            ('second','test-digest-b','旧格式','{"_sa_hide":false,"ext":1}',100,1)])
    record('GET')
    record('GET',override={'Cookie':'bad=fixture'})
    record('POST',data={'name':'demo'},override={'X-CSRF-Token':'stale'})
    for data in [{},{'name':''},{'name':'x'*101},{'name':'x','scopes':[]},{'name':'x','scopes':[9]},
                 {'name':'x','scopes':['other']},{'name':'x','scopes':['read']*30}]:
        record('POST',data=data)
    for i,raw in enumerate([{'name':'  操作员  ','scopes':['read','tokens','read']},{'name':'  '},{'name':'a'*100,'extra':7}]):
        status,issued,cache=fetch('POST',data=raw)
        assert status==200 and list(issued)==['id','token','scopes'] and re.fullmatch('[0-9a-f]{32}',issued['id'])
        secret=issued['token']
        with sqlite3.connect(database) as db:
            name,digest,scopes=db.execute('SELECT name,digest,scopes FROM scan_tokens WHERE id=?',(issued['id'],)).fetchone()
            assert hashlib.sha256(secret.encode()).hexdigest()==digest
        assert name==['操作员','API','a'*100][i] and json.loads(scopes)==issued['scopes']
        status,rows,_=fetch('GET')
        row=rows['items'][0]
        assert status==200 and row['id']==issued['id'] and row['revoked']==0
        assert secret not in str(rows) and digest not in str(rows)
        outputs.append((path,'issued',cache,name,issued['scopes']))
        for _ in range(2):
            status,revoke,cache=fetch('DELETE','/'+issued['id'])
            outputs.append((path,'revoked',status,revoke,cache))
        with sqlite3.connect(database) as db:
            assert db.execute('SELECT revoked FROM scan_tokens WHERE id=?',(issued['id'],)).fetchone()==(1,)
    record('DELETE','/missing')
    return outputs


def replay(client, volume, database):
    cookie = csrf = ''
    outputs = []
    origin = 'https://127.0.0.1:8443'
    code = (volume/'setup-code.txt').read_text()
    password = 'fixture-platform-password'

    def request(path, body=None, headers=None, method='POST', raw=None):
        nonlocal cookie, csrf
        client.cookies.clear()
        fields = {'Origin':origin, 'content-type':'application/json', **(headers or {})}
        if cookie:
            fields.setdefault('Cookie',cookie)
        res = client.request(method, '/api/trade/'+path, headers=fields,
                             content=raw if raw is not None else json.dumps(body).encode() if method=='POST' else None)
        data = res.json()
        if path in ('setup','login') and res.status_code==200:
            assert list(data)==['authenticated','csrf'] and data['authenticated']
            assert re.fullmatch('[A-Za-z0-9_-]{43}',data['csrf'])
            cookie_header = res.headers['set-cookie']
            match = re.fullmatch(r'(__Host-nmt-session=[A-Za-z0-9_-]{43})(; .+)',cookie_header)
            assert match and match[1]!=cookie
            cookie = match[1]
            csrf = data['csrf']
            data['csrf']='(csrf)'
            session_header = match[2]
        else:
            session_header = res.headers.get('set-cookie','')
            if session_header:
                session_header = re.sub(r'expires=[^;]*','expires=(time)',session_header,flags=re.I)
            if data.get('csrf'):
                assert data['csrf']==csrf
                data['csrf']='(csrf)'
        assert password not in res.text and code not in res.text
        # V2's secure frontend allows its own chart WASM. The remaining policy matches V1.
        policy = res.headers.get('content-security-policy','').replace(" 'wasm-unsafe-eval'",'')
        outputs.append((path,res.status_code,data,session_header,policy,
            *(res.headers.get(name) for name in ('cache-control','referrer-policy','x-content-type-options','x-frame-options','content-type'))))
        return res.status_code

    request('auth',method='GET')
    request('drawing-token',method='GET')
    for raw in (b'{}',b'null',b'[]',b'{',b'{"password":false}',b'{"password":"private","extra":"private"}'):
        request('setup',raw=raw)
    request('login',{'password':password})
    request('setup',{'password':password,'setup_code':'wrong'})
    request('setup',{'password':'short','setup_code':code})
    request('setup',{'password':password,'setup_code':code},headers={'Origin':'https://foreign.test'})
    assert request('setup',{'password':password,'setup_code':code})==200
    request('auth',method='GET')
    request('drawing-token',method='GET')
    request('drawing-token',method='GET',headers={'Host':'desk.example:8443'})
    outputs.extend(compare_operator_tokens(client,database,origin,cookie,csrf))
    request('setup',{'password':password,'setup_code':code})
    request('login',{'password':'x'*257})
    request('login',{'password':'wrong'})
    previous = cookie
    previous_csrf = csrf
    assert request('login',{'password':password})==200
    request('auth',headers={'Cookie':previous},method='GET')
    request('auth',method='GET')
    request('logout',{},headers={'X-CSRF-Token':previous_csrf})
    request('logout',{},headers={'X-CSRF-Token':csrf})
    request('auth',method='GET')
    for _ in range(11):
        request('setup',{'password':password})
    assert outputs[-1][1]==429
    return outputs


def check(reference):
    repo = Path(__file__).resolve().parents[1]
    binary = repo/'native/launcher/target/release/nas-market-run'
    with tempfile.TemporaryDirectory() as temp:
        root=Path(temp)
        sys.path.insert(0,str(reference.resolve()))
        os.environ.update(TRADING_DATA_DIR=str(root/'v1'),DB_PATH=str(root/'v1.sqlite'),BROKER_PROVIDER='disabled',
                          MARKET_DATA_PROVIDER='disabled', MARKET_DATA_ROUTES='{}', DRAWING_API_TOKEN='offline-drawing-token-fixture-for-cloud')
        from app import trade_api
        assert Path(trade_api.__file__).resolve().is_relative_to(reference.resolve())
        with TestClient(trade_api.app,base_url='https://127.0.0.1:8443') as client:
            expected=replay(client,root/'v1',root/'v1.sqlite')
        key,cert=certificate(root,'ec')
        env={**os.environ,'TRADING_DATA_DIR':str(root/'v2'),'DB_PATH':str(root/'v2.sqlite'),
             'TRADING_TLS_CERT':str(cert),'TRADING_TLS_KEY':str(key),'MARKET_INTERNAL_URL':'http://127.0.0.1:8000',
             'PATH':str(Path(sys.executable).parent)+os.pathsep+os.environ['PATH']}
        with subprocess.Popen([binary,'combined'],cwd=repo,env=env) as proc:
            try:
                with httpx.Client(base_url='https://127.0.0.1:8443',trust_env=False,verify=ssl.create_default_context(cafile=str(cert)),timeout=10) as client:
                    deadline=time.monotonic()+30
                    while proc.poll() is None:
                        try:
                            if client.get('/health').status_code==200:
                                break
                        except httpx.NetworkError:
                            pass
                        if time.monotonic()>deadline: raise TimeoutError('trade readiness')
                        time.sleep(.1)
                    actual=replay(client,root/'v2',root/'v2.sqlite')
                for index,(a,b) in enumerate(zip(expected,actual,strict=True)):
                    assert a==b,(index,a,b)
                print(f'{len(actual)} V1 TLS login and session responses matched')
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    assert proc.wait(timeout=32)==0


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference',type=Path,default=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'))
    args=parser.parse_args()
    if args.reference is None: parser.error('specify --reference')
    check(args.reference)
