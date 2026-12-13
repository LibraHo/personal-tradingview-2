"""Exercise HTTPS analysis, job ownership and notification recovery on loopback.

Run in a blank --network none container with only the scripts and tmpfs mounted.
The sample charts, mock completion, credentials, webhook and databases are local.
"""
from functools import partial
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import tempfile
from threading import Thread
import time
from urllib.parse import urlsplit

from check_trial_restore import gateway
from check_trial_tls import ORIGIN, certificate


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, document):
        data = json.dumps(document).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if urlsplit(self.path).path != '/api/bars':
            return self.send_error(404)
        rows = [dict(time=1796999700 + 300*i, open=100+i, high=102+i, low=99+i,
                     close=101+i, volume=500+i, session='regular') for i in range(80)]
        self.reply(dict(bars=rows, stale=False))

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path == '/v1/chat/completions':
            assert self.headers.get('Authorization') == 'Bearer ' + self.server.secret
            assert body['tool_choice'] == 'none' and body['stream'] is False
            facts = json.loads(body['messages'][1]['content'])
            assert facts['primary'] == '5m'
            assert set(facts['frames'][0]['indicators']) == {'MACD'}
            assert len(facts['frames']) == 2
            self.server.symbols.append(facts['symbol'])
            self.reply({'choices': [{'finish_reason': 'stop', 'message': {'content': '本地样本'}}]})
        elif self.path == '/notify':
            assert self.headers.get('X-Offline') == self.server.hook
            assert body['title'] and body['body']
            self.server.deliveries += 1
            self.reply({'result': {'ok': True}})
        else:
            self.send_error(404)


def wait_until(read, done, seconds=25):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = read()
        if done(value):
            return value
        time.sleep(.3)
    raise RuntimeError('Timed out waiting for a local job')


def check(root, server):
    base = f'http://127.0.0.1:{server.server_port}'
    cert, key = certificate(root)
    tls = ssl.create_default_context(cafile=str(cert))
    password = secrets.token_urlsafe(28)
    env = dict(PATH='/usr/local/bin:/usr/bin:/bin', HOME=str(root), TMPDIR=str(root),
               LANG='C.UTF-8', OPENBLAS_NUM_THREADS='1', PYTHONDONTWRITEBYTECODE='1',
               DB_PATH=str(root/'market.sqlite3'), TRADING_DATA_DIR=str(root/'trade'),
               TRADING_TLS_CERT=str(cert), TRADING_TLS_KEY=str(key), TRADING_URL=ORIGIN,
               MARKET_INTERNAL_URL=base, MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled',
               OPEND_HOST='127.0.0.1', MAX_ACTIVE_STREAMS='0', NAS_MARKET_QUOTE_TRIAL='1',
               MARKET_DATA_ROUTES='{"*":{"limit_pool":"disabled"}}')
    archive = {'X-Analysis-Archive': secrets.token_hex(32)}
    reports = {}
    with gateway(root, tls, env, password, True) as call:
        trade = partial(call, service='trade')
        cfg = dict(provider='openclaw', url=base, agent='offline', token=server.secret)
        assert trade('agent-settings', 'PUT', cfg)['saved']
        settings = trade('agent-settings')
        assert settings['has_token'] and server.secret not in json.dumps(settings)
        for symbol in ('SH.600000', 'US.AAPL'):
            body = dict(symbol=symbol, period='5m', references=['1d'], indicators=['MACD'])
            job = trade('market-analysis/jobs', 'POST', body, 202, extra=archive)['id']
            status = wait_until(lambda: trade('market-analysis/jobs/' + job), lambda r: r['state'] != 'running')
            assert status['state'] == 'done' and status['result']['analysis'] == '本地样本'
            reports[job] = status['result']
        assert server.symbols == ['SH.600000', 'US.AAPL']
        print('CN and US analysis queue, MACD, two timeframes and local completion OK', flush=True)
        channel = trade('notifications/channels', 'POST',
                        dict(name='offline', enabled=True, url=base+'/notify',
                             headers={'X-Offline': server.hook}, success_field='result.ok', success_value='true'))
        assert server.hook not in json.dumps(trade('notifications'))
        path = 'notifications/channels/' + channel['id'] + '/test'
        assert trade(path, 'POST', {})['status'] == 'pending'
        trade(path, 'POST', {}, 422)
        time.sleep(4)
        assert server.deliveries == 0 and trade('notifications')['records'][0]['status'] == 'pending'
        print('Trial did not deliver pending notification and refused duplicate enqueue', flush=True)
    # Only this process-local environment changes. The Docker network is still none.
    del env['NAS_MARKET_QUOTE_TRIAL']
    with gateway(root, tls, env, password, False) as call:
        trade = partial(call, service='trade')
        for job, result in reports.items():
            path = 'market-analysis/archive/' + job
            assert trade(path, extra=archive) == result
            trade(path, expected=404, extra={'X-Analysis-Archive': secrets.token_hex(32)})
        wait_until(lambda: trade('notifications')['records'], lambda rows: rows and rows[0]['status']=='accepted')
        time.sleep(3)
        assert server.deliveries == 1
        print('Archive isolation after restart and one local webhook delivery with ACK OK')


if __name__ == '__main__':
    if not __debug__ or {i for _, i in socket.if_nameindex()} != {'lo'}:
        raise SystemExit('Requires network none and Python assertions')
    os.chdir('/app')
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir='/tmp') as directory, ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as s:
        s.secret, s.hook = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
        s.symbols, s.deliveries = [], 0
        Thread(target=s.serve_forever, daemon=True).start()
        try:
            check(Path(directory), s)
        finally:
            s.shutdown()
