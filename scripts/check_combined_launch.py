"""Start both real HTTP entry points with ephemeral storage, TLS and disabled providers."""
import argparse
import json
import os
from pathlib import Path
import ssl
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import HTTPSHandler, ProxyHandler, build_opener


def check(launcher):
    with tempfile.TemporaryDirectory() as storage:
        root = Path(storage)
        key, cert = root/'key.pem', root/'cert.pem'
        subprocess.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1',
                        '-subj','/CN=localhost','-addext','subjectAltName=IP:127.0.0.1',
                        '-keyout',str(key),'-out',str(cert)], check=True, capture_output=True)
        http = build_opener(ProxyHandler({}),HTTPSHandler(context=ssl.create_default_context(cafile=str(cert))))
        def get(url):
            with http.open(url,timeout=2) as response:
                return response.read()
        env = {**os.environ,'DB_PATH':str(root/'market.sqlite3'),'TRADING_DATA_DIR':str(root/'trade'),
               'TRADING_TLS_KEY':str(key),'TRADING_TLS_CERT':str(cert),'MARKET_DATA_PROVIDER':'disabled',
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
                assert b'data-market-entry="public"' in get(chart+'/')
                assert b'<div id="root">' in get(trade+'/trade')
                assert json.loads(get(trade+'/api/trade/auth')) == {'authenticated':False,'setup_required':True,'csrf':None}
                try:
                    get(trade+'/api/trade/accounts')
                except HTTPError as e:
                    assert e.code==401
                else:
                    raise AssertionError('unauthenticated accounts request was accepted')
            finally:
                if child.poll() is None:
                    child.terminate()
                    if child.wait(timeout=32) != 0:
                        raise RuntimeError(f'launcher did not stop gracefully, exit {child.returncode}')
        print('HTTP chart and TLS trade services ready, protected accounts verified, both workers stopped')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--launcher',default='nas-market-run')
    check(parser.parse_args().launcher)
