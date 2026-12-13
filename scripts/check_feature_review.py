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
    def do_POST(self):
        if self.path != '/v1/chat/completions':
            return super().do_POST()
        assert self.headers.get('Authorization') == 'Bearer ' + self.server.secret
        payload = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = payload['messages']
        facts = json.loads(messages[1]['content'])
        assert set(facts['frames'][0]['indicators']) == {'MACD'}
        assert len(facts['frames']) == self.server.frame_count
        assert facts['frames'][0]['structure'] == self.server.preview
        if self.server.frame_count == 1:
            assert '只解读主周期' in messages[0]['content']
        self.reply({'choices':[{'finish_reason':'stop','message':{'content':'本地样本'}}]})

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
            server.preview, server.frame_count = preview, 2
            job = call('market-analysis/jobs','POST',body,202,service='trade',extra=owner)['id']
            state = wait_until(lambda: call('market-analysis/jobs/'+job, service='trade'),
                               lambda row: row['state']!='running')
            assert state['state']=='done', state.get('error')
            facts = state['result']['structure']
            assert facts['volume'][-1]['volume']==(579 if market=='CN' else 578) and len(facts['paths'])==3
            assert facts == preview and len(facts['strokes']) == len(lines)+1
            assert call('market-analysis/archive/'+job,service='trade',extra=owner)==state['result']
            server.frame_count = 1
            for expected, key in [('done',preview['key']), ('failed','0'*64)]:
                body.update(references=[], structure_key=key)
                job = call('market-analysis/jobs','POST',body,202,service='trade')['id']
                state = wait_until(lambda: call('market-analysis/jobs/'+job, service='trade'),
                                   lambda row: row['state']!='running')
                assert state['state'] == expected, state.get('message')
                if expected == 'done':
                    assert state['result']['structure'] == preview
                else:
                    assert '行情已变化' in state['message']
            query = dict(symbol=symbol, period='5m', drawing_focus='strokes', references=[])
            for preflight in (True,False):
                job = call('market-analysis/jobs','POST',dict(query,preflight=preflight),202,service='trade',extra=owner)['id']
                state = wait_until(lambda: call('market-analysis/jobs/'+job, service='trade'),
                                   lambda row: row['state']!='running')
                assert state['state']=='done',state.get('message')
                if preflight:
                    assert state['result']['higher'] and state['result']['issues']
                else:
                    assert state['result']['structure']==preview
                    page = call('market-analysis/archive',service='trade',extra=owner)
                    assert page['reports'][0]['id']=='draw-strokes-'+job
                    assert call('market-analysis/archive/draw-strokes-'+job,service='trade',extra=owner)==state['result']
            print(market,'archive, drawing replay, AI evidence, stale rejection, preflight and liquidity OK')


if __name__=='__main__':
    if not __debug__ or {i for _,i in socket.if_nameindex()}!={'lo'}:
        raise SystemExit('Use --network none in an isolated test container')
    import nasmarket_scan_native as native
    import random
    from app import structure as s
    rng = random.Random(240)
    for _ in range(35):
        bars = [[i+1,v,v+1,v-1,v,100] for i in range(200) for v in [rng.uniform(10,120)]]
        assert s.report_anchors(bars) == s._reference_anchors(bars)
        p = [bars[i][col] for i,col in s.report_anchors(bars)]
        zones = s.centers(p)
        assert zones == s._reference_centers(p)
        indices = [i for i,_ in s.report_anchors(bars)]
        hist = s.momentum(bars)
        assert hist == s._reference_momentum(bars)
        assert s.candidates(p,zones,indices,hist) == s._reference_candidates(p,zones,indices,hist)
    assert native.overlaps([100.,110.,103.,115.]) == [(0,103.,110.,0)]
    assert native.sample_issues([36000,39600], '30m',False,False,2)
    os.chdir('/app')
    with tempfile.TemporaryDirectory(dir='/tmp') as tmp, ThreadingHTTPServer(('127.0.0.1',0),ChartFixture) as server:
        server.secret = secrets.token_urlsafe(32)
        server.symbols = []
        Thread(target=server.serve_forever,daemon=True).start()
        try:
            verify(Path(tmp),server)
        finally:
            server.shutdown()
