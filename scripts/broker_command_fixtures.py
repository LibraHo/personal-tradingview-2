"""V1 and V2 exercise the same local simulated broker through the trade HTTP contract."""
import hashlib
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import re
from threading import Thread
import time


@contextmanager
def strategy_market():
    calls = []

    class Market(BaseHTTPRequestHandler):
        def do_POST(self):
            assert self.path == '/api/strategy/evaluate'
            body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
            calls.append(body)
            failed = body['config']['name'] == '模拟指标异常'
            result = {'detail': '指标未就绪'} if failed else {
                'stale': False, 'bar_time': 1800000000, 'bar_end': 1800000300,
                'buy': False, 'sell': False, 'close': 100, 'live': True}
            self.send_response(400 if failed else 200)
            self.send_header('Content-Type', 'application/json')
            self.end_headers()
            self.wfile.write(json.dumps(result).encode())

    with ThreadingHTTPServer(('127.0.0.1', 0), Market) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f'http://127.0.0.1:{server.server_port}', calls
        finally:
            server.shutdown()
            thread.join()


def replay(client, volume, actions):
    origin = 'https://127.0.0.1:8443'
    headers = {'Origin':origin}
    setup = client.post('/api/trade/setup', headers=headers, json={
        'setup_code':(volume/'setup-code.txt').read_text(), 'password':'local-fixture-password'})
    assert setup.status_code == 200, setup.text
    headers['X-CSRF-Token'] = setup.json()['csrf']
    token = setup.cookies['__Host-nmt-session']
    owner = hashlib.sha256(token.encode()).hexdigest()
    results = []
    start = time.time()
    sid = None

    def call(path, value=None, *, method='POST', overrides=None, expected=None):
        nonlocal sid
        sent=time.time()
        r=client.request(method, '/api/trade/'+path, headers={**headers,**(overrides or {})}, json=value)
        if expected is not None:
            assert r.status_code==expected,(path,r.status_code,r.text)
        data=r.json()
        if path=='strategies/save' and r.status_code==200:
            sid=data['id']
            assert re.fullmatch('[a-f0-9]{32}',sid)
        if sid and path.startswith('strategies'):
            path=path.replace(sid,'(strategy)')
        def normalized(obj):
            if sid and obj==sid:
                return '(strategy)'
            if isinstance(obj,list):
                return [normalized(i) for i in obj]
            if not isinstance(obj,dict):
                return obj
            result={}
            for key,field in obj.items():
                if key=='owner':
                    assert not path.startswith('strategies')
                    assert field==owner
                    result[key]='(session)'
                elif key=='preview_id':
                    assert re.fullmatch('[A-Za-z0-9_-]{32}',field)
                    result[key]='(preview)'
                elif key=='expires' and path.startswith('strategies'):
                    assert start+599 <= field <= time.time()+600.01
                    result[key]='(arm expiry)'
                elif key=='expires':
                    assert sent+19 <= field <= time.time()+20.01
                    result[key]='(preview expiry)'
                elif key=='created' or (key=='updated' and path.startswith('strategies')):
                    assert start <= field <= time.time()
                    result[key]='(operation time)'
                else:
                    result[key]=normalized(field)
            return result
        assert 'fixture-secret-input' not in r.text
        results.append((path,r.status_code,normalized(data),r.headers.get('cache-control'),r.headers.get('x-frame-options')))
        return data

    def log():
        return actions.read_text().splitlines() if actions.exists() else []

    acc='123456789123456789'
    from test_strategies import config
    cfg=config()
    call('strategies/events',method='GET',expected=422)
    call('strategies/save',cfg,overrides={'X-CSRF-Token':'wrong'},expected=403)
    call('strategies/save',cfg,expected=200)
    call('strategies/test',{},expected=400)
    call('strategies/test',{**cfg,'name':'模拟指标异常'},expected=400)
    call('strategies/test',cfg,expected=200)
    arm=dict(id=sid,acc_id=acc,env='SIMULATE',confirm='ARM STRATEGY',owner='supplied')
    call('strategies/arm',arm,expected=400)
    call('strategies/start',dict(id=sid,enabled=True),expected=200)
    call('strategies/arm',arm,overrides={'Origin':'https://other.example'},expected=403)
    assert call('strategies/arm',arm,expected=200)['arm']['executions']==0
    call('strategies',method='GET',expected=200)
    assert call('strategies/disarm',dict(id=sid),expected=200)['arm'] is None
    call('strategies/events?id=ignored&id='+sid,method='GET',expected=200)
    call('strategies/start',dict(id=sid,enabled=False),expected=200)
    call('strategies/delete',dict(id=sid),expected=200)
    call('strategies/events?id='+sid,method='GET',expected=404)
    assert not log()
    order=dict(acc_id=acc,env='SIMULATE',code='US.SNDK',side='BUY',order_type='NORMAL',
               qty=10,price=100,session='RTH',time_in_force='DAY')
    for path,body,verb in [('unlock',{'acc_id':'?bad','confirm':'','password':'fixture-secret-input'},'POST'),
                            ('unlock',{'acc_id':acc,'confirm':'no','password':'fixture-secret-input'},'POST'),
                            ('preview',[],'POST'),('commit',{'preview_id':False,'operation_id':'x'},'POST'),
                            ('commit',{'preview_id':'🟢'*129,'operation_id':'a'*36},'POST'),
                            ('commit',{'preview_id':'x','operation_id':'x'*32},'POST'),
                            ('presets',{'quantities':[]},'PUT'),('reconcile',{},'POST'),
                            ('acknowledge',{'operation_id':True,'confirmation':None},'POST'),
                            ('protection/resume',{},'POST')]:
        call(path,body,method=verb)
    call('preview',order,overrides={'X-CSRF-Token':'wrong'},expected=403)
    call('preview',order,overrides={'Origin':'https://other.example'},expected=403)
    call('presets',{'quantities':[3,8],'stops':[1,2.5],'option_quantities':[2]},method='PUT',expected=200)
    call('presets',method='GET',expected=200)
    target=''
    for i,(kind,state) in enumerate((('PLACE','ACCEPTED'),('MODIFY','ACCEPTED'),('CANCEL','ACCEPTED'),('PLACE','UNKNOWN'))):
        payload={**order,'action':kind}
        if kind in ('MODIFY','CANCEL'):
            payload.update(order_id=target,qty=9,price=99)
        if i==3:
            payload['code']='US.LOST'
        before=len(log())
        preview=call('preview',payload,expected=200)
        assert len(log())==before
        body=dict(preview_id=preview['preview_id'],operation_id=f'{i+1:032x}')
        first=call('commit',body,expected=200)
        assert first['state']==state,first
        assert call('commit',body,expected=200)==first
        assert len(log())==before+1
        if i==0:
            target=first['result'][0]['order_id']
    journal=call('journal?acc_id='+acc+'&env=SIMULATE',method='GET',expected=200)
    assert all('owner' not in item for item in journal['operations']) and len(journal['operations'])==4
    call('acknowledge',{'operation_id':body['operation_id'],'confirmation':''},expected=400)
    call('reconcile',{'operation_id':body['operation_id']},expected=200)
    call('lock',{'ignored':1},expected=200)
    return results, [json.loads(line) for line in log()]
