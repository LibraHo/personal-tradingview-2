"""Exercise the V2 combined gateway on synthetic data inside a disposable container."""
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import tempfile
from threading import Thread
from http.server import ThreadingHTTPServer

from check_trial_analysis import Fixture, wait_until
from check_trial_restore import gateway
from check_trial_tls import ORIGIN, certificate, request


class ChartFixture(Fixture):
    def do_GET(self):
        if not self.path.startswith('/api/bars?'):
            return self.send_error(404)
        rows = []
        for i in range(80):
            value = 100 + abs(i % 10 - 5)
            rows.append(dict(time=1796999700 + 300*i, open=value, high=value+.15,
                             low=value-.15, close=value, volume=500+i, session='regular'))
        self.reply(dict(bars=rows, stale=False))


def verify(root, server):
    cert, key = certificate(root)
    tls = ssl.create_default_context(cafile=str(cert))
    base = f'http://127.0.0.1:{server.server_port}'
    env = dict(PATH='/usr/local/bin:/usr/bin:/bin', HOME=str(root), TMPDIR=str(root),
               LANG='C.UTF-8', OPENBLAS_NUM_THREADS='1', PYTHONDONTWRITEBYTECODE='1',
               DB_PATH=str(root/'market.sqlite3'), TRADING_DATA_DIR=str(root/'trade'),
               TRADING_TLS_CERT=str(cert), TRADING_TLS_KEY=str(key), TRADING_URL=ORIGIN,
               MARKET_INTERNAL_URL=base, MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled',
               OPEND_HOST='127.0.0.1', MAX_ACTIVE_STREAMS='0', NAS_MARKET_QUOTE_TRIAL='1',
               MARKET_DATA_ROUTES='{"*":{"limit_pool":"disabled"}}')
    owner = {'X-Analysis-Archive': secrets.token_hex(32)}
    with gateway(root, tls, env, secrets.token_urlsafe(28), True) as call:
        cfg = dict(provider='openclaw', url=base, agent='offline', token=server.secret)
        assert call('agent-settings', 'PUT', cfg, service='trade')['saved']
        for market,symbol in [('CN','SH.600000'), ('US','US.AAPL')]:
            route = '/api/radar/heatmap?kind=liquidity&market='+market
            data = json.loads(request(None, route)[0])
            blocked = json.loads(request(None, route+'&page=flows', expected=422)[0])
            assert ('东方财富' if market=='CN' else '未提供行业') in blocked['detail'], blocked
            assert data['market']==market and data['days']==[]
            drawing = call('market-analysis/structure?symbol='+symbol+'&period=5m', service='trade')
            preview = drawing['structure']
            lines = drawing['proposals'][0]['lines']
            assert preview['strokes'][-len(lines):] == [[line['points'][1]['time'], line['points'][1]['price']] for line in lines]
            assert {p['id'] for p in drawing['proposals']} >= {'swing-strokes','chan-center','chan-range'}
            assert preview['period']=='5m' and preview['platforms'] and preview['volume']
            zone = preview['platforms'][-1]
            assert zone['range_low'] <= zone['low'] < zone['high'] <= zone['range_high']
            body = dict(symbol=symbol, period='5m', references=['1d'], indicators=['MACD'])
            job = call('market-analysis/jobs','POST',body,202,service='trade',extra=owner)['id']
            state = wait_until(lambda: call('market-analysis/jobs/'+job, service='trade'),
                               lambda row: row['state']!='running')
            assert state['state']=='done', state.get('error')
            facts = state['result']['structure']
            assert facts['volume'][-1]['volume']==578 and len(facts['paths'])==3
            assert facts['platforms'] and len(facts['strokes'])>7
            assert call('market-analysis/archive/'+job,service='trade',extra=owner)==state['result']
            print(market,'archive, chart structure, volume and liquidity route OK')


if __name__=='__main__':
    if not __debug__ or {i for _,i in socket.if_nameindex()}!={'lo'}:
        raise SystemExit('Use --network none in an isolated test container')
    os.chdir('/app')
    with tempfile.TemporaryDirectory(dir='/tmp') as tmp, ThreadingHTTPServer(('127.0.0.1',0),ChartFixture) as server:
        server.secret = secrets.token_urlsafe(32)
        server.symbols = []
        Thread(target=server.serve_forever,daemon=True).start()
        try:
            verify(Path(tmp),server)
        finally:
            server.shutdown()
