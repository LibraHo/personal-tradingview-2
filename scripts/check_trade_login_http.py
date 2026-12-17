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
from broker_command_fixtures import replay as replay_commands, strategy_market
from agent_gateway_fixtures import replay as replay_agent
from archive_http_fixtures import OWNER, seed_reports, archive_requests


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


def compare_notifications(client, database, origin, cookie, csrf):
    path = '/api/trade/notifications'
    headers = {'Origin':origin, 'Cookie':cookie, 'X-CSRF-Token':csrf}
    outputs = []

    def request(method, suffix='', override=None, data=None):
        client.cookies.clear()
        res = client.request(method, path+suffix, headers={**headers, **(override or {})},json=data)
        assert 'fixture-private' not in res.text
        return res

    def check(method, suffix='', override=None):
        res = request(method, suffix, override)
        outputs.append((path+suffix, res.status_code, res.text, res.headers.get('cache-control')))
        return res

    check('GET', '/profiles', {'Cookie':'invalid=fixture'})
    assert check('GET', '/profiles').status_code == 200
    with sqlite3.connect(database) as db:
        db.execute("CREATE TABLE IF NOT EXISTS scan_monitors(id TEXT PRIMARY KEY,payload TEXT NOT NULL,updated REAL NOT NULL)")
        db.execute("CREATE TABLE IF NOT EXISTS scan_events(cursor INTEGER PRIMARY KEY AUTOINCREMENT,event_id TEXT UNIQUE,monitor_id TEXT,symbol TEXT,payload TEXT)")
        db.execute("INSERT INTO scan_monitors VALUES('fixture',?,1)", (json.dumps({'id':'fixture','name':'离线','enabled':False}),))
        for ident in ['z','a']:
            channel = {'name':'示例 '+ident,'id':ident,'monitor_ids':['fixture'],'all_monitors':False,
                       'confirmation':'all','enabled':False,'routing_revision':2,'extension':[2**95, 1e-6]}
            # A future last-attempt keeps this offline queue out of the delivery worker.
            secret = {'url':'fixture-private' if ident=='z' else '', 'headers':{'demo':'fixture-private'} if ident=='a' else {}}
            db.execute("INSERT INTO notification_channels VALUES(?,?,?,0,1e12,'',0)",
                       (ident,json.dumps(channel),json.dumps(secret)))
        for i in range(106):
            state = ['pending','retry','sending','delivered','unknown'][i%5]
            db.execute("""INSERT INTO notification_outbox(id,channel_id,event_id,message,status,next_attempt,created,updated)
                          VALUES(?,?,?,'{}',?,1e12,?,?)""",
                       (f'r{i}', 'a' if i%2 else 'z',f'event{i}',state,i+0.25,i+0.75))
    for suffix in ['', '/profiles']:
        info = check('GET', suffix).json()
        assert len(info['records'])==100 and info['records'][0]['id']=='r105'
        assert [c['id'] for c in info['channels']]==['z','a']
        assert info['channels'][0]['has_url'] and not info['channels'][0]['has_headers']
    check('DELETE', '/channels/z', {'X-CSRF-Token':'stale'})
    check('POST', '/channels/missing/test')
    accepted = request('POST', '/channels/z/test')
    receipt = accepted.json()
    assert accepted.status_code==200 and re.fullmatch('[0-9a-f]{32}',receipt['id']) and receipt['status']=='pending'
    with sqlite3.connect(database) as db:
        event, message, created, updated = db.execute("SELECT event_id,message,created,updated FROM notification_outbox WHERE id=?",
                                                     (receipt['id'],)).fetchone()
        assert re.fullmatch('test:[0-9a-f]{32}',event) and time.time()-15 < created == updated <= time.time()
        outputs.append((path,'test message',message,receipt['status']))
    check('POST','/channels/z/test')
    with sqlite3.connect(database) as db:
        db.execute("UPDATE notification_outbox SET created=1 WHERE id=?", (receipt['id'],))
    check('POST','/channels/z/test')
    check('DELETE','/channels/z')
    check('DELETE','/channels/z')
    with sqlite3.connect(database) as db:
        assert db.execute('SELECT status FROM notification_outbox WHERE id=?',(receipt['id'],)).fetchone()==('cancelled',)
        changes = db.execute("SELECT id,status FROM notification_outbox WHERE id LIKE 'r%' ORDER BY id").fetchall()
        outputs.append((path,'persisted',changes))
    def edit(method,suffix,data,status):
        res = request(method,suffix,data=data)
        assert res.status_code==status, (method,status,res.status_code,res.text)
        return res
    for data in [{}, {'name':' '}, {'name':'example','unexpected':1}, {'name':'example','format':'xml'},
                 {'name':'example','body_field':'title'}, {'name':'example','success_field':'bad..field'},
                 {'name':'example','extra_fields':{str(i):'' for i in range(21)}},
                 {'name':'example','url':'relative'}, {'name':'example','url':'https://example.invalid','headers':{'Host':'example.invalid'}},
                 {'name':'example','url':'https://example.invalid','monitor_ids':['missing']}]:
        res=edit('POST','/channels',data,422)
        outputs.append(('invalid channel',res.text))
    data={'name':'  渠道一  ','url':'https://example.invalid/fixture-private',
          'headers':{'X-Demo':'fixture-private'},'monitor_ids':['fixture','fixture'],
          'confirmation':'preview','daily_limit':32,'extra_fields':{'z':'汉字','first':'é'}}
    res=edit('POST','/channels',data,200)
    ident=res.json()['id']
    assert re.fullmatch('[0-9a-f]{32}',ident)
    suffix='/channels/'+ident
    def state():
        with sqlite3.connect(database) as db:
            payload,secret,cursor=db.execute('SELECT payload,secret,cursor FROM notification_channels WHERE id=?',(ident,)).fetchone()
            # Compare credential bytes only by digest; keep them out of diagnostics.
            return payload.replace(ident,'(id)'),hashlib.sha256(secret.encode()).hexdigest(),cursor
    outputs.append(('created',res.text.replace(ident,'(id)'),state()))
    for data,status in [
        ({'name':'更名','format':'form','body_field':'message','success_field':'ok.code','success_value':'1'},200),
        ({'name':'换地址','url':'https://other.invalid'},422),
        ({'name':'换地址','url':'https://other.invalid','headers':{}},200),
        ({'name':'IPv6','url':'HTTP://[fe80::1%25eth0]:00443/path?k=v','headers':{}},200),
        ({'name':'别名','url':'https://[vA1.fixture]:65535?'},200),
        ({'name':'无效地址','url':'https://[127.0.0.1]/'},422),
        ({'name':'无效地址','url':'https://example.invalid:65536/'},422),
        ({'name':'无效地址','url':'https://主机.invalid/'},422),
        ({'name':'清空','monitor_ids':[],'all_monitors':True},200),
        ({'name':'确认','enabled':'false','confirmation':'all','daily_limit':'10'},200),
        ({'name':'无效','headers':{'x-demo':'含中文'}},422),
        ({'name':'无效','enabled':None},422),
    ]:
        res=edit('PUT',suffix,data,status)
        outputs.append(('updated',res.text.replace(ident,'(id)'),state()))
    res=edit('PUT','/channels/missing',{'name':'未创建'},404)
    outputs.append(('missing',res.text))
    with sqlite3.connect(database) as db:
        db.execute('UPDATE notification_channels SET last_attempt=1e12 WHERE id=?',(ident,))
    edit('PUT',suffix,{'name':'补发','enabled':True,'monitor_ids':['fixture'],'all_monitors':False,'confirmation':'preview'},200)
    with sqlite3.connect(database) as db:
        for number,monitor,confirmation in [(1,'fixture','preview'),(2,'unused','preview'),(3,'fixture','confirmed')]:
            event={'event_id':'backlog-'+str(number),'monitor_id':monitor,'name':'试算','symbol':'US.S P~Y','period':'5m',
                   'session_mode':'all','time':1700000000.9999998,'detected_at':-2208988800,
                   'confirmation':confirmation,'delivery_kind':'delayed'}
            db.execute('INSERT INTO scan_events(event_id,monitor_id,symbol,payload) VALUES(?,?,?,?)',
                       (event['event_id'],monitor,event['symbol'],json.dumps(event)))
    res=edit('PUT',suffix,{'name':'扩展','enabled':True,'all_monitors':True,'confirmation':'all'},200)
    with sqlite3.connect(database) as db:
        owed=db.execute("SELECT event_id,status,message FROM notification_outbox WHERE channel_id=? AND event_id LIKE 'backlog-%' ORDER BY event_id",(ident,)).fetchall()
        assert [r[0] for r in owed]==['backlog-1']
    outputs.append(('expanded',res.text.replace(ident,'(id)'),state(),owed))
    return outputs


def compare_agent_configuration(client,database,origin,cookie,csrf):
    path,alias='/api/trade/agent-settings','/api/trade/plan-agent'
    headers={'Cookie':cookie,'Origin':origin,'X-CSRF-Token':csrf}
    results=[]
    def request(method,endpoint,body=None,extra=None):
        client.cookies.clear()
        res=client.request(method,endpoint,headers={**headers,**(extra or {})},json=body)
        assert 'private-fixture' not in res.text
        results.append((endpoint,method,res.status_code,res.text,res.headers.get('cache-control')))
        return res
    assert request('GET',path).json()=={'provider':'server','url':'','agent':'','has_token':False}
    request('GET',alias,extra={'Cookie':'bad=fixture'})
    request('PUT',path,{'provider':'server'},extra={'X-CSRF-Token':'stale'})
    for i,(data,status) in enumerate([
        ({'provider':'server'},200),({'provider':'local'},200),({'provider':' local '},422),
        ({'provider':'openclaw','url':'https://example.invalid'},422),
        ({'provider':'openclaw','url':'https://Example.invalid:443/path///','agent':' bot_1 ','token':' private-fixture '},200),
        ({'provider':'openclaw','url':'https://Example.invalid:443/path','agent':'bot-2'},200),
        ({'provider':'local','token':'ignored-private-fixture','url':'other','agent':'ignored'},200),
        ({'provider':'server'},200),
        ({'provider':'openclaw','url':'https://new.invalid'},422),
        ({'provider':'openclaw','url':'https://Example.invalid:443/path','agent':'restored','token':''},200),
        ({'provider':'openclaw','url':'https://Example.invalid:443/path','token':'中文'},422),
        ({'provider':'openclaw','url':'https://example.invalid?x','token':'private-fixture'},422),
        ({'provider':'openclaw','url':'HTTPS://example.invalid:99999','token':'private-fixture'},422),
        ({'provider':'openclaw','url':'http://[::1]:8765/','token':'other-private-fixture'},200),
        ({'provider':'openclaw','url':'https://例子.example/','token':'private-fixture'},200),
        ({'provider':'openclaw','url':'https://example＠host.invalid/','token':'private-fixture'},422),
        ({'provider':'openclaw','url':'https://[fe80::1%25wlan]','token':'private-fixture'},200),
        ({'provider':'openclaw','url':'https://[::1]tail/','token':'private-fixture'},422),
        ({'provider':'openclaw','url':'https://:@host.invalid/#','token':'private-fixture'},200),
        ({'provider':'openclaw','url':'hTTps://h\nost.invalid/','token':'private-fixture'},200),
        ({'provider':'openclaw','agent':'中文'},422),
        ({'provider':'server','extra':None},422),({'provider':'local','token':'x'*8193},422),
    ]):
        result=request('PUT',path if i%2 else alias,data)
        assert result.status_code==status,(i,result.status_code)
        request('GET',alias if i%2 else path)
        request('GET','/api/trade/market-analysis?symbol=US.SPY&period=1m')
        with sqlite3.connect(database) as db:
            provider,url,token,agent=db.execute('SELECT provider,url,token,agent FROM plan_fill_settings WHERE id=1').fetchone()
            results.append(('stored provider',provider,url,hashlib.sha256(token.encode()).hexdigest(),agent))
    return results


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
        issued = time.time()
        res = client.request(method, '/api/trade/'+path, headers=fields,
                             content=raw if raw is not None else json.dumps(body).encode() if method=='POST' else None)
        data = res.json()
        if path == 'state' and res.status_code == 200:
            assert issued <= data['server_time'] <= time.time()
            data['server_time'] = '(request time)'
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
    for query in ('state','accounts','presets','journal','journal?acc_id=fixture&env=SIMULATE',
                  'snapshot?env=SIMULATE','snapshot?acc_id=fixture&env=SIMULATE',
                  'quote','quote?code=&code=US.SPY','options?code=us.spy','options?code=us.ß&expiry=',
                  'options/nearest?code=a&expiry=&direction=C','options/nearest?code=a&expiry=',
                  'options/size?acc_id=f&env=SIMULATE&code=us.t&side=BUY&fraction=1&price=2.5',
                  'options/size?acc_id=f&env=S&code=u&side=b&fraction=1&price=bad',
                  'options/size?acc_id=f&env=S&code=u&side=b&fraction=1&price=NaN',
                  'options/size?acc_id=f&env=S&code=u&side=b&fraction=1&price=1_000'):
        request(query,method='GET',headers={'Cookie':'__Host-nmt-session=invalid'})
        request(query,method='GET')
    outputs.extend(compare_operator_tokens(client,database,origin,cookie,csrf))
    outputs.extend(compare_notifications(client,database,origin,cookie,csrf))
    archive = '/api/trade/market-analysis/archive'
    archive_headers = {'Cookie':cookie,'Origin':origin}
    first = client.get(archive,headers={**archive_headers,'X-Analysis-Archive':OWNER})
    assert first.status_code == 200, (first.status_code,first.text)
    seed_reports(database)
    for suffix, owner in archive_requests():
        res = client.get(archive+suffix,headers={**archive_headers,**owner})
        outputs.append((archive+suffix,res.status_code,res.text,res.headers.get('cache-control')))

    outputs.extend(compare_agent_configuration(client,database,origin,cookie,csrf))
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


def replay_drawing_gateway(client, database):
    # Both gateways call the same isolated upstream, reset to the same drawing revision.
    with sqlite3.connect(database) as db:
        db.execute("DELETE FROM settings WHERE key IN ('workspace','drawing_revision')")
    token = os.environ['DRAWING_API_TOKEN']
    base = dict(symbol='US.SPY', period='1d', kind='horizontal', id='gateway-1', price=14.5)
    item = 'objects/gateway-1?symbol=US.SPY&period=1d&kind=horizontal'
    trace = []
    def send(method, path, status, body=None, **headers):
        r = client.request(method, '/api/drawings/'+path, headers={'Authorization':'Bearer '+token,
            'Origin':'https://external-chart.example', **headers}, json=body)
        assert r.status_code == status, (method,path,r.status_code,r.text)
        with sqlite3.connect(database) as db:
            saved = db.execute("SELECT key,value FROM settings WHERE key IN ('workspace','drawing_revision') ORDER BY key").fetchall()
        trace.append((method,path,r.status_code,r.content,saved,
                      [r.headers.get(k) for k in ('cache-control','www-authenticate','content-type','x-frame-options')]))
    for header in ('', 'bearer '+token, 'Bearer incorrect'):
        send('GET','capabilities',401,Authorization=header)
        send('PATCH','unknown',401,Authorization=header)
    send('GET','capabilities',200)
    send('POST','capabilities',404)
    send('POST','objects',201,base)
    send('POST','objects',200,base)
    send('GET','objects?symbol=US.TEST&symbol=US.SPY&period=1d',200)
    send('PATCH',item,409,{'price':20},**{'If-Match':'"0"'})
    send('PATCH',item,200,{'price':20},**{'If-Match':'"1"'})
    send('PUT','visibility',200,{'symbol':'US.SPY','period':'1d','hidden':True})
    send('DELETE',item,200)
    send('GET','objects',200)
    send('PUT','objects',404)
    send('POST','objects',413,{'text':'x'*33000},Authorization='invalid')
    return trace


def compare_simulated_commands(repo, root, trade_api, binary, cert, env):
    from unittest.mock import patch
    with strategy_market() as (url, requests), patch.dict(os.environ, MARKET_INTERNAL_URL=url, NO_PROXY='127.0.0.1', no_proxy='127.0.0.1'):
        compare_commands(repo, root, trade_api, binary, cert, {**env, 'MARKET_INTERNAL_URL':url,
                                                              'NO_PROXY':'127.0.0.1', 'no_proxy':'127.0.0.1'})
        assert [r['lease'] for r in requests[:3]] == [False, False, True]
        assert requests[:3] == requests[3:]


def compare_commands(repo, root, trade_api, binary, cert, env):
    fixtures = str(repo/'tests')
    sys.path.insert(0, fixtures)
    from broker_tls_fixture import Paper
    reference = root/'command-reference'
    reference_actions = root/'reference-actions.jsonl'
    os.environ['BROKER_FIXTURE_ACTIONS'] = str(reference_actions)
    with TestClient(trade_api.create_app(data_dir=reference,broker=Paper()),
                    base_url='https://127.0.0.1:8443') as client:
        expected, calls = replay_commands(client,reference,reference_actions)
    current = root/'command-rust'
    current_actions = root/'current-actions.jsonl'
    worker_env={**env,'BROKER_PROVIDER':'broker_tls_fixture:Paper','TRADING_DATA_DIR':str(current),
                'DB_PATH':str(root/'command-market.sqlite'),'BROKER_FIXTURE_ACTIONS':str(current_actions),
                'PYTHONPATH':os.pathsep.join([fixtures,env.get('PYTHONPATH','')])}
    with subprocess.Popen([binary,'combined'],cwd=repo,env=worker_env) as proc:
        try:
            with httpx.Client(base_url='https://127.0.0.1:8443',trust_env=False,
                              verify=ssl.create_default_context(cafile=str(cert)),timeout=10) as client:
                deadline=time.monotonic()+30
                while True:
                    if proc.poll() is not None:
                        raise RuntimeError('simulated broker service exited')
                    try:
                        if client.get('/health').status_code==200: break
                    except httpx.NetworkError:
                        pass
                    if time.monotonic()>deadline:raise TimeoutError('simulated broker readiness')
                    time.sleep(.1)
                actual, observed = replay_commands(client,current,current_actions)
            for i,(a,b) in enumerate(zip(expected,actual,strict=True)):
                assert a==b,(i,a,b)
            assert observed==calls
            print(f'{len(actual)} simulated broker responses and {len(calls)} broker actions matched V1')
        finally:
            if proc.poll() is None:
                proc.terminate()
                assert proc.wait(timeout=32)==0


def check(reference):
    repo = Path(__file__).resolve().parents[1]
    binary = repo/'native/launcher/target/release/nas-market-run'
    with tempfile.TemporaryDirectory() as temp:
        root=Path(temp)
        sys.path.insert(0,str(reference.resolve()))
        os.environ.update(TRADING_DATA_DIR=str(root/'v1'),DB_PATH=str(root/'v1.sqlite'),BROKER_PROVIDER='disabled',
                          MARKET_DATA_PROVIDER='disabled', MARKET_DATA_ROUTES='{}', MARKET_INTERNAL_URL='http://127.0.0.1:8000',
                          DRAWING_API_TOKEN='offline-drawing-token-fixture-for-cloud')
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
                            # Let the chart worker finish startup recovery before seeding
                            # synthetic pending, retrying and in-flight notifications.
                            if (client.get('/health').status_code==200 and
                                    client.get('http://127.0.0.1:8000/api/status').status_code==200):
                                break
                        except httpx.NetworkError:
                            pass
                        if time.monotonic()>deadline: raise TimeoutError('trade readiness')
                        time.sleep(.1)
                    actual=replay(client,root/'v2',root/'v2.sqlite')
                    with TestClient(trade_api.app,base_url='https://127.0.0.1:8443') as old:
                        drawing_expected = replay_drawing_gateway(old,root/'v2.sqlite')
                        inventory = repo/'docs/ROUTES.md'
                        agent_expected = replay_agent(old,root/'v2.sqlite',inventory)
                    agent_actual = replay_agent(client,root/'v2.sqlite',inventory)
                    for a,b in zip(agent_actual,agent_expected,strict=True):
                        assert a==b,(a,b)
                    print(f'{len(agent_actual)} scoped agent gateway responses matched V1')
                    drawing_actual = replay_drawing_gateway(client,root/'v2.sqlite')
                    for a,b in zip(drawing_actual,drawing_expected,strict=True):
                        assert a==b, (a,b)
                    print(f'{len(drawing_actual)} drawing gateway responses and database revisions matched V1')
                for index,(a,b) in enumerate(zip(expected,actual,strict=True)):
                    if a[0]=='/api/trade/market-analysis?symbol=US.SPY&period=1m' and a[2]==200:
                        assert a[:3]==b[:3] and a[4:]==b[4:]
                        baseline=json.loads(a[3])
                        assert json.loads(b[3])==dict(baseline,comparisons=baseline['higher'])
                    elif a[:3]==('/api/trade/plan-agent','PUT',422) and json.loads(a[3])=={'detail':'请求字段或格式不正确'} and b!=a:
                        assert b[:3]==a[:3] and b[4:]==a[4:]
                        assert json.loads(b[3])=={'detail':'请检查 OpenClaw Agent ID'}
                    else:
                        assert a==b,(index,a,b)
                print(f'{len(actual)} V1 TLS login and session responses matched')
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    assert proc.wait(timeout=32)==0

        compare_simulated_commands(repo,root,trade_api,binary,cert,env)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference',type=Path,default=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'))
    args=parser.parse_args()
    if args.reference is None: parser.error('specify --reference')
    check(args.reference)
