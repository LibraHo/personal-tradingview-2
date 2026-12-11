"""Replay the V1 platform login contract against the production Rust TLS listener."""
import argparse
import json
import os
from pathlib import Path
import re
import ssl
import subprocess
import sys
import tempfile
import time

import httpx
from fastapi.testclient import TestClient
from check_combined_launch import certificate


def replay(client, volume):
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
    for raw in (b'{}',b'null',b'[]',b'{',b'{"password":false}',b'{"password":"private","extra":"private"}'):
        request('setup',raw=raw)
    request('login',{'password':password})
    request('setup',{'password':password,'setup_code':'wrong'})
    request('setup',{'password':'short','setup_code':code})
    request('setup',{'password':password,'setup_code':code},headers={'Origin':'https://foreign.test'})
    assert request('setup',{'password':password,'setup_code':code})==200
    request('auth',method='GET')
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
                          MARKET_DATA_PROVIDER='disabled', MARKET_DATA_ROUTES='{}')
        from app import trade_api
        assert Path(trade_api.__file__).resolve().is_relative_to(reference.resolve())
        with TestClient(trade_api.app,base_url='https://127.0.0.1:8443') as client:
            expected=replay(client,root/'v1')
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
                    actual=replay(client,root/'v2')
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
