"""Offline process-level industry routes on a temporary SQLite fixture.

Use the default loopback Granian worker or pass --launcher to also exercise
Rust's HTTP listener and private Unix workers. No provider/broker is enabled.
"""
import argparse
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app.industry_liquidity import DDL, BAR_DDL


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--launcher', type=Path, help='built nas-market-run; requires Unix sockets')
    args = parser.parse_args()
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        database = folder/'fixture.sqlite3'
        with sqlite3.connect(database) as db:
            db.execute(DDL)
            db.execute(BAR_DDL)
            payload = {'z':dict(symbol='z', name='测试', turnover=100, share=.25, rise=None),
                       'a':dict(symbol='a', name='A', turnover=300, share=.75, rise=1)}
            db.execute('INSERT INTO industry_daily VALUES(?,?,?,?,?)',
                       ('CN','2026-12-22','opend',1797916500,json.dumps(payload,ensure_ascii=False)))
        # CN limit_pool defaults to Eastmoney independently of the global
        # market provider; explicitly disable it to exercise the source gate
        # without starting any external HTTP requests.
        env = {**os.environ,'DB_PATH':str(database),'TRADING_DATA_DIR':tmp,
               'BROKER_PROVIDER':'disabled','MARKET_DATA_PROVIDER':'disabled',
               'MARKET_DATA_ROUTES':'{"CN":{"limit_pool":"disabled"}}',
               'OPENCLAW_BASE_URL':'','OPENCLAW_GATEWAY_TOKEN':'',
               'OPEND_HOST':'127.0.0.1','NAS_MARKET_SNAPSHOT_DATE':'2026-12-23'}
        for key in ('OPEND_LOGIN_SOCKET','NAS_MARKET_QUOTE_TRIAL','NAS_MARKET_UPSTREAM_SOCKET',
                    'TRUSTED_USER_HEADER'):
            env.pop(key,None)
        command = ([str(args.launcher.resolve()),'chart','--local-port',str(port)] if args.launcher
                   else [sys.executable,'-m','app.transport','chart','--host','127.0.0.1','--port',str(port)])
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def get(path):
            try:
                with opener.open(f'http://127.0.0.1:{port}{path}',timeout=3) as response:
                    return response.status,json.load(response)
            except urllib.error.HTTPError as exc:
                return exc.code,json.load(exc)

        with (folder/'server.log').open('w+') as log:
            with subprocess.Popen(command,cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT) as child:
                try:
                    deadline = time.monotonic()+30
                    while True:
                        if child.poll() is not None:
                            raise RuntimeError(f'服务启动失败：{child.returncode}')
                        try:
                            with socket.create_connection(('127.0.0.1',port),timeout=.2):
                                break
                        except OSError:
                            if time.monotonic()>=deadline:
                                raise RuntimeError('本地服务未监听')
                            time.sleep(.1)
                    canonical=get('/api/radar/liquidity?market=CN')
                    heatmap=get('/api/radar/heatmap?market=CN&kind=liquidity')
                    bars=get('/api/radar/heatmap?market=CN&kind=liquidity&page=bars')
                    gate=get('/api/radar/heatmap?market=CN&kind=liquidity&page=flows')
                    invalid=get('/api/radar/liquidity?market=HK')
                    assert canonical==heatmap and canonical[0]==200
                    assert canonical[1]['days'][0]['rows'][0]['share']==.25
                    assert bars[0]==200 and bars[1]['days']==[]
                    assert gate==(422,{'detail':'当前行情源未启用东方财富行业资金'})
                    assert invalid==(422,{'detail':'未知市场'})
                    print('5 HTTP fixture checks passed; provider and broker disabled')
                finally:
                    if child.poll() is None:
                        child.terminate()
                        child.wait(timeout=30)
                    log.seek(0)
                    print(log.read())
                if child.returncode!=0:
                    raise RuntimeError(f'服务退出失败：{child.returncode}')


if __name__=='__main__':
    main()
