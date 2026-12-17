"""Compare the production Rust chart listener with the frozen V1 HTTP app on one SQLite fixture."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
from pathlib import Path
import random
import re
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

import httpx
from fastapi.testclient import TestClient
from archive_http_fixtures import OWNER, seed_reports, archive_requests
from uvicorn.middleware.proxy_headers import ProxyHeadersMiddleware

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / 'native/launcher/target/release/nas-market-run'
HEADERS = ('content-type', 'content-length', 'cache-control')


def check(reference):
    sys.path.insert(0, str(reference.resolve()))
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        db_path = root / 'market.sqlite3'
        os.environ.update(DB_PATH=str(db_path), TRADING_DATA_DIR=str(root/'trade'),
                          MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled', MARKET_DATA_ROUTES='{"CN":{"names":"opend"}}',
                          OPEND_HOST='127.0.0.1', OPEND_PORT='1',
                          DRAWING_API_TOKEN='offline-drawing-token-fixture-for-cloud',
                          TRUSTED_USER_HEADER='X-Cloud-Operator', DEFAULT_SYMBOLS='US.SPY,,SH.600000',
                          TRADING_URL='https://[::1]:9443/path', PUBLIC_TRADING_URL='https://ExAmple.test:443/')
        from app import main as original
        assert Path(original.__file__).resolve().is_relative_to(reference.resolve())
        original.STATIC = ROOT / 'app/static'
        trusted = {'X-Cloud-Operator': 'fixture'}
        with (subprocess.Popen([BINARY, 'chart'], cwd=ROOT,
                               env={**os.environ, 'PATH': str(Path(sys.executable).parent)+os.pathsep+os.environ['PATH']})
              as child, httpx.Client(base_url='http://127.0.0.1:8000', trust_env=False, timeout=15) as new):
            try:
                deadline = time.monotonic() + 30
                while True:
                    if child.poll() is not None:
                        raise RuntimeError(f'chart exited before readiness: {child.returncode}')
                    try:
                        if new.get('/api/status', headers=trusted).status_code == 200:
                            break
                    except httpx.NetworkError:
                        pass
                    if time.monotonic() > deadline:
                        raise TimeoutError('chart readiness')
                    time.sleep(.1)
                old = TestClient(ProxyHeadersMiddleware(original.app, trusted_hosts='127.0.0.1'),
                                 base_url='http://127.0.0.1:8000', client=('127.0.0.1',50000), raise_server_exceptions=False)
                comparisons = 0

                def compare(path, headers=trusted):
                    nonlocal comparisons
                    a, b = old.get(path, headers=headers), new.get(path, headers=headers)
                    assert b.status_code == a.status_code, (path, a.status_code, b.status_code)
                    if path.startswith('/api/market-analysis?') and a.status_code==200:
                        periods=['1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo']
                        us=path.startswith('/api/market-analysis?symbol=US.')
                        period=path.split('&period=')[-1]
                        if not us:
                            periods.remove('240m')
                            if period=='240m':period='1d'
                        periods.remove(period)
                        assert b.json()==dict(a.json(),comparisons=periods),path
                        assert int(b.headers['content-length'])==len(b.content)
                        assert all(a.headers.get(k)==b.headers.get(k) for k in ('content-type','cache-control'))
                        comparisons+=1
                        return
                    assert b.content == a.content, (path, len(a.content), len(b.content))
                    for name in HEADERS:
                        assert a.headers.get(name) == b.headers.get(name), (path, name, a.headers, b.headers)
                    comparisons += 1

                for route in ['/', '/chart?symbol=US.SPY', '/trade', '/api/settings/theme',
                              '/api/settings/workspace','/api/settings/templates','/api/settings/depth-US.BRK.A']:
                    for identity in ({}, trusted):
                        compare(route, identity)

                for route in ('/api/cache/status', '/api/cache/status?symbol=', '/api/cache/status?symbol=US.SPY',
                              '/api/cache/status?symbol=US.SPY&symbol=invalid', '/api/cache/status?symbol=invalid&symbol=us.spy',
                              '/api/cache/status?symbol=US.ß', '/api/cache/status?other=value'):
                    for identity in ({}, trusted):
                        compare(route, identity)

                now = time.time()
                with sqlite3.connect(db_path) as db:
                    db.executemany('INSERT OR REPLACE INTO symbol_names VALUES(?,?,?)', [
                        ('SH.600000', '浦发银行', now), ('SZ.000001', '旧名称', now - 90000),
                        ('SH.BK100', None, now), ('SZ.LIST12', '自选', now + 60),
                        ('US.SPY', 'other provider', now)])
                for query in ('', 'symbols=', 'symbols=invalid', 'prefer_cache=bad',
                              'symbols=US.SPY&prefer_cache=2', 'symbols=sh.600000',
                              'symbols=SH.BK100,sh.600000,SZ.LIST12', 'symbols=US.ß',
                              'symbols=us.spy,sz.000001,SH.600000,US.Q,SZ.999999&prefer_cache=YES',
                              'symbols=sz.000001,US.Q,SZ.999999,US.Z,sh.600000&prefer_cache=1',
                              'symbols=US.Q,US.Q&prefer_cache=false', 'symbols=%1cUS.Q%0b,%09US.Q%09',
                              'symbols=BAD&symbols=SZ.LIST12&prefer_cache=no&prefer_cache=T',
                              'symbols='+','.join('US.'+str(i) for i in range(100)),
                              'symbols='+','.join('US.'+str(i) for i in range(101))):
                    for identity in ({}, trusted):
                        compare('/api/symbols/names?'+query, identity)

                for symbol in ('US.SPY','SH.600000','SZ.BK200','invalid','US.ß'):
                    for period in ('1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'):
                        for identity in ({},trusted):
                            compare(f'/api/market-analysis?symbol={symbol}&period={period}', identity)
                compare('/api/market-analysis?symbol=US.SPY&period=unknown',trusted)

                archive = '/api/market-analysis/archive'
                compare(archive, {**trusted,'X-Analysis-Archive':OWNER})
                seed_reports(db_path)
                for suffix, owner in archive_requests():
                    compare(archive+suffix, {**trusted, **owner})
                    compare(archive+suffix, owner)

                for host in ('[::1]:8000', '[::1]', 'example.test:9443', 'EXAMPLE.TEST', '127.0.0.1:8000'):
                    for identity in ({}, trusted):
                        compare('/api/trading-config', {**identity, 'host':host})

                # Include JSON from older SQLite writers, duplicate keys, non-UTF-8 blobs and
                # binary64 values on both sides of Python's fixed/scientific display boundaries.
                rng = random.Random(512)
                values = [struct.unpack('>d',rng.getrandbits(64).to_bytes(8,'big'))[0] for _ in range(10000)]
                numbers = [n for n in values if math.isfinite(n)]
                cases = [
                    'null', 'true', '[]', '{}', '"light"', '[1.25e00,-0,-0.0,1e15,1e16,0.00001,0.0001]',
                    '{"b":1,"a":9,"b":3,"nested":{"_sa_internal":"x","_safe":"y","public":true}}',
                    json.dumps(['换行\n😀', 'a\tb', 2**500, -(2**128), {'$serde_json::private::Number':'42'}]),
                    json.dumps(numbers), json.dumps({'unicode':'工作区'}).encode('utf-16'), b'{"old":3}',
                ]
                with sqlite3.connect(db_path) as db:
                    for raw in cases:
                        for key in ['theme','templates','depth-US.AAPL','workspace']:
                            db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)', (key,raw))
                        db.commit()
                        for key in ['theme','templates','depth-US.AAPL','workspace']:
                            compare('/api/settings/'+key)
                    # The unchanged-drawings response uses revision only, even for corrupt workspace JSON.
                    db.execute("INSERT OR REPLACE INTO settings VALUES('workspace','broken')")
                    db.execute("INSERT OR REPLACE INTO settings VALUES('drawing_revision','+0007')")
                    db.commit()
                    compare('/api/settings/workspace?drawings_only=true&since=7')
                    db.execute("INSERT OR REPLACE INTO settings VALUES('workspace','{}')")
                    db.commit()
                for path in ('workspace','theme','templates','other','depth-US.1','depth-US.BRK.A'):
                    for query in ('', '?drawings_only=on&since=7', '?drawings_only=f&since=-1',
                                  '?since=1.0','?since=2_000','?since=invalid','?drawings_only=bad',
                                  '?since=7&since=&drawings_only=bad','?since=oops&since=7',
                                  '?since=999999999999999999999999','?drawings_only=T&since=0','?unknown=a%2Bb'):
                        compare('/api/settings/'+path+query)
                comparisons += compare_writes(root, db_path, old, new, original, trusted)
                comparisons += compare_workspaces(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_drawings(old,new,Path(original.DB),db_path)
                comparisons += compare_scanner(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_plan_writes(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_scan_results(old,new,original,db_path,trusted)
                comparisons += compare_review(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_ledger(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_ledger_edits(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_plans(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_imports(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_review_edits(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_push_profiles(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_jobs(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_watchlists(old,new,Path(original.DB),db_path,trusted)
                comparisons += compare_tokens(old,new,Path(original.DB),db_path)
                comparisons += compare_scope_preview(old,new,Path(original.DB),db_path,trusted)
                old.close()
                print(f'{comparisons} frozen V1 HTTP responses matched, including {len(numbers)} binary64 values per setting')
            finally:
                if child.poll() is None:
                    child.terminate()
                    if child.wait(timeout=30):
                        raise RuntimeError('chart did not shut down gracefully')


def compare_writes(root, database, old, new, original, trusted):
    # Start V1 and V2 with identical rows. Each implementation owns its own database from here.
    legacy = root/'v1.sqlite3'
    with sqlite3.connect(database) as source, sqlite3.connect(legacy) as target:
        source.backup(target)
    original.DB = str(legacy)
    comparisons = 0

    def put(key, raw, extra=None):
        nonlocal comparisons
        route = '/api/settings/'+key
        headers = {**trusted, 'content-type':'application/json', **(extra or {})}
        a, b = (client.put(route, headers=headers, content=raw) for client in (old,new))
        assert b.status_code == a.status_code and b.content == a.content, (
            key, len(raw), a.status_code, b.status_code, a.content[:300], b.content[:300])
        for name in HEADERS:
            assert a.headers.get(name) == b.headers.get(name), (key,name)
        with sqlite3.connect(legacy) as first, sqlite3.connect(database) as second:
            sql = 'SELECT value,typeof(value) FROM settings WHERE key=?'
            assert first.execute(sql,(key,)).fetchone() == second.execute(sql,(key,)).fetchone(), (key,len(raw))
        comparisons += 1

    for value in ('light','dark',None,'blue',{},0,True):
        for initialize in (True,False,'false'):
            put('theme', json.dumps({'value':value,'initialize':initialize}).encode())
    for headers in ({'X-Cloud-Operator':''}, {'Origin':'https://other.test'}, {'Sec-Fetch-Site':'cross-site'},
                    {'Origin':'http://127.0.0.1:8000'}, {'Origin':'https://other.test','Sec-Fetch-Site':'same-origin'},
                    {'Origin':'https://127.0.0.1:8000','X-Forwarded-Proto':'https'}):
        put('theme',b'{"value":"light"}',headers)
    for body in (b'{}',b'null',b'[]',b'{',b'{"value":"dark","initialize":"?"}', b'{"value":"light","drawing_revision":1.0}',
                 b'{"value":"light","drawing_revision":{}}',b'{"value":1,"value":"dark"}'):
        put('theme',body)
    for ctype in ('application/json; charset=utf-8','text/plain','application/example+json'):
        put('theme',b'{"value":"dark"}',{'content-type':ctype})
    # The stored template has V1's ASCII escapes and spacing; HTTP returns compact UTF-8.
    for value in (None,True,3.125,-0.0,[1e-5,1e-6,1e16,2**140],{'z':'中文😀','a':'\x7f','_sa_tag':0},
                  ['a'*99996], ['a'*99997],['界'*17000], 'x'*150000):
        put('templates',json.dumps({'value':value},ensure_ascii=False).encode())
    depth = dict(enabled=True,cached=False,amount=1e12,qty=-0.0,count=3)
    for change in ({},{'count':5.0},{'extra':'中文'},{'enabled':1},{'cached':None},{'qty':'1'},
                   {'amount':-1},{'amount':1e12+1},{'qty':True},{'count':True},{'count':4},{'count':{}}):
        put('depth-US.BRK.A', json.dumps({'value':{**depth,**change}}).encode())
    for k in ('other','depth-US.1','workspace'):
        put(k,b'{"value":true}')
    # An existing UTF-16 value requires the compatibility decoder on initialize.
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            db.execute("INSERT OR REPLACE INTO settings VALUES('theme',?)",(json.dumps('dark').encode('utf-16'),))
    put('theme',b'{"value":"light","initialize":true}')

    for client, path in ((old,legacy),(new,database)):
        with sqlite3.connect(path) as db:
            db.execute("DELETE FROM settings WHERE key='theme'")
        def initialize(i):
            res = client.put('/api/settings/theme',headers=trusted,json={'value':['light','dark'][i%2],'initialize':True})
            assert res.status_code == 200
            return res.json()['value']
        with ThreadPoolExecutor(max_workers=8) as pool:
            winners = set(pool.map(initialize,range(32)))
        with sqlite3.connect(path) as db:
            winner = json.loads(db.execute("SELECT value FROM settings WHERE key='theme'").fetchone()[0])
        assert winners == {winner} and winner in ('dark','light')
    return comparisons


def compare_workspaces(old, new, legacy, database, trusted):
    route = '/api/settings/workspace'
    sql = "SELECT key,value,typeof(value) FROM settings WHERE key IN ('workspace','drawing_revision') ORDER BY key"
    count = 0

    def seed(workspace, revision):
        for path in (legacy, database):
            with sqlite3.connect(path) as db:
                db.execute("DELETE FROM settings WHERE key IN ('workspace','drawing_revision')")
                for key, value in [('workspace', workspace), ('drawing_revision', revision)]:
                    if value is not None:
                        db.execute('INSERT INTO settings VALUES(?,?)', (key, value))

    def check(method, query='', payload=None):
        nonlocal count
        headers = {**trusted, 'content-type':'application/json'}
        wire = json.dumps(payload, ensure_ascii=False).encode() if isinstance(payload,dict) else payload
        a, b = (c.request(method, route+query, headers=headers, content=wire) for c in (old,new))
        assert (a.status_code, a.content) == (b.status_code, b.content), (method, query, a.status_code, b.status_code, a.content[:160], b.content[:160])
        for name in HEADERS:
            assert a.headers.get(name) == b.headers.get(name), (method, query, name)
        with sqlite3.connect(legacy) as first, sqlite3.connect(database) as second:
            assert first.execute(sql).fetchall() == second.execute(sql).fetchall(), (method,query,'persisted rows')
        count += 1
        return a.json() if a.status_code == 200 else None

    points = [{'time':1,'price':2**54+1,'ignore':0},{'time':2,'price':2**54+1}]
    key = 'US.SPY:1m'
    legacy_chart = {'drawings':{key:[1,None,{'id':'a','price':2},{'id':'a','price':3,'visible':0},
                                          {'id':'','price':4,'timeframeScope':'all','color':'invalid'}]+[5]*110},
                    'trends':{key:[points,{'points':points,'extend':'invalid'}]},
                    'fibos':{key:[{'points':points,'levels':[1,1.0,0.618,4.236],'levelColors':{'0_1':'#AabbCC','０.５':'#ABCDEF','bad':'no'}},
                                  {'points':points,'levels':[-1]}]},
                    'measures':{key:[{'points':points,'axis':'horizontal'},{'points':points,'axis':'vertical'}]},
                    'drawingsHidden':{key:[], 'CN:1d':['x']}, 'layout':'旧','extra':{'_sa_legacy':2**81+1,'名字':'🐈'}}
    seed(None, None)
    check('GET','?drawings_only=true')
    first = check('PUT',payload={'value':legacy_chart})
    assert first['drawing_revision'] == 1 and not first['drawings_conflict']
    changed = check('GET','?drawings_only=true&since=0')
    assert len(changed['value']['markets']['US']['drawings'][key]) == 99
    check('GET','?drawings_only=true&since=1')
    conflict = {'activeMarket':'CN','markets':{'CN':{'layout':6},'US':{},'HK':{'名字':'恒生'}},'note':'保留'}
    for rev in (None,0,-1,27):
        payload = {'value':conflict}
        if rev is not None:
            payload['drawing_revision'] = rev
        saved = check('PUT',payload=payload)
        assert saved['drawings_conflict'] and saved['drawing_revision'] == 1 and saved['value']['markets']['HK'] == conflict['markets']['HK']
    simple = {'drawings':{key:[1]}}
    assert check('PUT',payload={'drawing_revision':1,'value':simple})['drawing_revision'] == 2
    assert check('PUT',payload={'drawing_revision':2,'value':{'drawings':{key:[1.0]}}})['drawing_revision'] == 2
    check('GET')
    check('PUT',payload={'value':{'notes':'界'*32000}})
    # V2 accepts larger workspaces. Test both limits and atomic rejection.
    for size in (35000,50000,360000):
        payload={'value':{'markets':{'US':{'notes':'界'*size}}}}
        assert old.put(route,json=payload,headers=trusted).status_code==413
        response=new.put(route,json=payload,headers=trusted)
        if size==360000:
            assert response.status_code==413,response.status_code
            assert new.get(route,headers=trusted).json()['value']['markets']['US']['notes']=='界'*50000
        else:
            assert response.status_code==200 and response.json()['value']['markets']['US']['notes']=='界'*size
        count+=1
    for rev in ('-10','-1','0','9','99','1000000000000000000000000'):
        seed('{}',rev)
        check('PUT',payload={'value':simple,'drawing_revision':int(rev)})
    seed('{}','0')
    assert not check('PUT',payload=b'{"value":{},"drawing_revision":-0}')['drawings_conflict']
    seed('broken','corrupt')
    check('GET','?drawings_only=true')
    check('PUT',payload={'value':{}})
    return count


def compare_drawings(old, new, legacy, database):
    root = '/api/drawings/'
    auth = {'Authorization':'Bearer '+os.environ['DRAWING_API_TOKEN']}
    count = 0

    def seed(workspace, revision):
        for path in (legacy,database):
            with sqlite3.connect(path) as db:
                db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)',('workspace',json.dumps(workspace)))
                db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)',('drawing_revision',str(revision)))

    def check(method, route, body=None, headers=None, status=None):
        nonlocal count
        h = {'content-type':'application/json', **(auth if headers is None else headers)}
        wire = json.dumps(body,ensure_ascii=False).encode() if body is not None and not isinstance(body,bytes) else body
        a,b = (c.request(method,root+route,headers=h,content=wire) for c in (old,new))
        if route=='capabilities' and a.status_code==200:
            assert b.status_code==200 and b.json()==dict(a.json(),
                trend_tools=['text','parallel','center','band','channel'],group_metadata=True)
            assert int(b.headers['content-length'])==len(b.content)
            assert all(a.headers.get(k)==b.headers.get(k) for k in ('content-type','cache-control','www-authenticate'))
            count+=1
            return b.json()
        assert (a.status_code,a.content)==(b.status_code,b.content),(method,route,a.status_code,b.status_code,a.content[:160],b.content[:160])
        assert status is None or status==a.status_code,(method,route,status,a.status_code)
        for name in (*HEADERS,'www-authenticate'):
            assert a.headers.get(name)==b.headers.get(name),(method,route,name)
        with sqlite3.connect(legacy) as first, sqlite3.connect(database) as second:
            sql = "SELECT key,value FROM settings WHERE key IN ('drawing_revision','workspace') ORDER BY key"
            assert first.execute(sql).fetchall()==second.execute(sql).fetchall(),(method,route,'rows')
        count += 1
        return a.json()

    seed({'layout':1,'drawings':{'odd':[3], 'US.SPY:1m':[3]},
          'drawingsHidden':{'old':True},'private':{'_sa_old':0},'notes':'画线'},0)
    for headers in ({},{'X-Cloud-Operator':'user'},{'Authorization':'bearer '+os.environ['DRAWING_API_TOKEN']},auth):
        check('GET','capabilities',headers=headers)
        check('GET','objects',headers=headers)
        check('POST','objects',b'x'*32769,headers=headers)
    for query in ('?symbol=US.SPY','?symbol=','?symbol=SH.１２３４５６','?symbol=US.ABCDEFGHIJKLM',
                  '?symbol=US.SPY&symbol=SH.600000','?period=1d','?period=3m','?symbol=SZ.BK10&period=120m'):
        check('GET','objects'+query)
    base = {'symbol':'US.SPY','period':'5m','kind':'horizontal','id':'cloud.test'}
    points = [{'time':1,'price':2},{'time':2,'price':2}]
    q = '?symbol=US.SPY&period=5m&kind=horizontal'
    obj = {**base,'price':2**54+1,'timeframeScope':'all'}
    check('POST','objects',obj,status=201)
    check('POST','objects',obj,status=200)
    check('POST','objects',{**obj,'price':2**54},status=409)
    check('POST','objects',obj,{**auth,'If-Match':'"0"'},status=409)
    for changes in ({'price':False},{'lineStyle':True},{'color':'red'},{'id':' '},{'kind':3},
                    {'timeframeScope':None},{'unknown':3},{'symbol':'HK.001'},{'period':'3m'}):
        check('POST','objects',{**obj,**changes},status=422)
    for route,change in [('objects/cloud.test'+q,{'id':'new'}),
                         ('objects/cloud.test'+q,{'lineWidth':2.0}),('objects/missing'+q,{}),
                         ('objects/cloud.test?symbol=US.SPY',{}),('objects/cloud.test'+q,None)]:
        check('PATCH',route,change)
    check('PATCH','objects/cloud.test'+q,{'color':'#ABCdef'},{**auth,'If-Match':'"1"'},200)
    check('GET','objects?period=30m')
    for kind,extra in [('trend',{'points':points,'extend':'both'}),('fib',{'points':points,'levels':[1.0,1,0.618],
                            'levelColors':{'０.５':'#fFeEcc','0_1':'#000000'}}),('measure',{'points':points,'axis':'horizontal'})]:
        check('POST','objects',{**base,**extra,'kind':kind},status=201)
    for kind,extra in [('fib',{'points':points,'levelColors':{'nan':'#ffffff'}}),
                       ('fib',{'points':points,'levels':[0]*33}),('measure',{'points':points,'axis':'vertical'}),
                       ('trend',{'points':points,'extend':'bad'})]:
        check('POST','objects',{**base,**extra,'kind':kind},status=422)
    visibility = {'symbol':'US.SPY','period':'1m','hidden':True}
    for body in (visibility,{**visibility,'hidden':1},{**visibility,'extra':0},visibility):
        check('PUT','visibility',body)
    check('PUT','visibility',visibility,{**auth,'If-Match':'1'},409)
    check('DELETE','objects/cloud.test'+q,headers={**auth,'If-Match':'stale'},status=409)
    check('DELETE','objects/cloud.test'+q,status=200)
    check('DELETE','objects/cloud.test'+q,status=404)
    check('GET','objects')
    seed({'drawings':{'US.SPY:5m':list(range(1,101))}},100)
    check('POST','objects',obj,status=409)
    seed({'notes':'界'*360000},0)
    check('POST','objects',obj,status=413)
    seed({},0)
    for client,path in ((old,legacy),(new,database)):
        res = client.post(root+'objects',headers=auth,json={'symbol':'SH.600000','period':'1d','kind':'horizontal','price':3})
        assert res.status_code==201 and re.fullmatch('agent-[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}',res.json()['object']['id'])
        with sqlite3.connect(path) as db:
            value=json.loads(db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()[0])
            assert value['markets']['CN']['drawings']['SH.600000:1d']==[res.json()['object']]
    return count


def compare_scanner(old,new,legacy,database,trusted):
    records = [
        ('US.AAPL','5m','all','confirmed','US','alpha'),('SH.600000','1d','regular','preview','CN','beta'),
        ('US.T ~+*','3m','extended','confirmed','US','alpha'),('US.MSFT','1d','all','preview','US','beta'),
        ('','1m','all','confirmed','US','alpha'),('US.AAPL','','all','confirmed','US','alpha')]
    tokens = {'reader':['read'],'manager':['manage'],'admin':['tokens'],'full':['read','manage','tokens'],'revoked':['read']}
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            for ident, scopes in tokens.items():
                token='fixture-'+ident
                db.execute('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,0,?)',
                           (ident,hashlib.sha256(token.encode()).hexdigest(),ident,json.dumps(scopes),int(ident=='revoked')))
            for seq,ident in enumerate(('alpha','beta','tokens-old','带 名','~special')):
                plan={'name':ident,'id':ident,'formula':[2**80,1e-5],'_sa_hidden':3}
                db.execute('INSERT OR REPLACE INTO scan_plans VALUES(?,1,?,?)',(ident,json.dumps(plan),seq//2))
            for i,(symbol,period,mode,confirmation,market,plan) in enumerate(records):
                payload={'symbol':symbol,'period':period,'session_mode':mode,'confirmation':confirmation,'market':market,
                         'plan_id':plan,'cursor':-77,'chart_url':'previous','message':'成交','_sa_hidden':7}
                db.execute('INSERT INTO scan_events(cursor,event_id,monitor_id,symbol,payload) VALUES(?,?,?,?,?)',
                           (i+17,'evt-'+str(i),'mon-'+plan,symbol,json.dumps(payload)))
            # Plan deletion preserves the monitor snapshot in both databases.
            db.execute("INSERT INTO scan_monitors VALUES('keep-monitor',?,0)", (json.dumps({"id":"keep-monitor","enabled":False}),))
    count=0
    def check(method,path,headers):
        nonlocal count
        a,b=(c.request(method,path,headers=headers) for c in (old,new))
        assert (a.status_code,a.content)==(b.status_code,b.content), (method,path,a.status_code,b.status_code,a.content[:256],b.content[:256])
        for name in (*HEADERS,'www-authenticate'):
            assert a.headers.get(name)==b.headers.get(name),(method,path,name)
        count+=1
    for token in ('', 'fixture-revoked', 'fixture-reader', 'fixture-manager', 'fixture-admin', 'fixture-full'):
        headers = {'Authorization':'Bearer '+token} if token else {}
        check('GET', '/api/v1/markets', headers)
    for base in ('/api/scanner','/api/v1'):
        for identity in ({},trusted,{'Authorization':'Basic x'},{'Authorization':'bearer fixture-missing'},
                         {'Authorization':'Bearer fixture-revoked'},{'Authorization':'Bearer fixture-reader'},
                         {'Authorization':'Bearer fixture-manager'},{'Authorization':'Bearer fixture-admin'},
                         {'Authorization':'bEaReR fixture-full'}):
            for route in ('/plans','/plans/alpha','/plans/tokens-old','/plans/%74okens-old','/events?limit=2'):
                check('GET',base+route,identity)
        allowed=trusted if base.endswith('scanner') else {'Authorization':'Bearer fixture-full'}
        for route in ('/plans/%E5%B8%A6%20%E5%90%8D','/plans/~special','/plans/missing','/plans/','/plans/alpha/',
                      '/events','/events?after=18&limit=2','/events?limit=1&limit=4','/events?symbol=US.AAPL',
                      '/events?confirmation=preview&market=CN','/events?period=3m&plan_id=alpha&monitor_id=mon-alpha',
                      '/events?after=-1','/events?limit=501','/events?after=1.0&limit=3','/events?limit=x',
                      '/events?confirmation=bad','/events?after=2000','/events?after=0&limit=500'):
            check('GET',base+route,allowed)
        for identity in (dict(allowed,Origin='https://external.test'),{}, {'Authorization':'Bearer fixture-reader'}, allowed):
            check('DELETE',base+'/plans/alpha',identity)
        for path in (legacy,database):
            with sqlite3.connect(path) as db:
                assert not db.execute("SELECT 1 FROM scan_plans WHERE id='alpha'").fetchone()
                assert db.execute("SELECT payload FROM scan_monitors WHERE id='keep-monitor'").fetchone()==(json.dumps({"id":"keep-monitor","enabled":False}),)
                db.execute("INSERT INTO scan_plans VALUES('alpha',1,'{}',0)")
    return count


def compare_plan_writes(old,new,legacy,database,trusted):
    import re
    count=0
    for base,headers in [('/api/scanner',trusted),('/api/v1',{'Authorization':'Bearer fixture-manager'})]:
        plan={'name':'试算😀','rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':3}}],
              'scope':{'kind':'symbols','symbols':['US.TEST'],'_sa_private':'保留','wide':2**90}}
        ids=['','']
        def call(method,suffix,data,expected):
            nonlocal count
            replies=[]
            for i,(client,path) in enumerate(zip([old,new],[legacy,database],strict=True)):
                uri=base+'/plans'+suffix.replace('{id}',ids[i])
                response=client.request(method,uri,headers=headers,json=data)
                assert response.status_code==expected,(uri,response.status_code,response.text[:300])
                if expected==200:
                    result=response.json()
                    ident,updated=result['id'],result['updated']
                    assert re.fullmatch('[0-9a-f]{32}',ident) and abs(time.time()-updated)<20
                    if suffix=='':ids[i]=ident
                    with sqlite3.connect(path) as db:
                        stored=db.execute('SELECT version,payload,updated FROM scan_plans WHERE id=?',(ident,)).fetchone()
                    assert stored[0]==result['version'] and stored[2]==updated
                    canon=lambda text:text.replace(ident,'fixture_id').replace(str(updated),'NOW')
                    replies.append((canon(response.text),canon(stored[1])))
                else:
                    replies.append(response.text)
            assert replies[0]==replies[1], (method,suffix,replies)
            count+=1
        call('POST','',plan,200)
        call('PUT','/{id}',{**plan,'join':'any','rules':[{'name':'小时线','op':'eq','left':{'name':'MACD','line':'顶部钝化'},
              'right':{'name':'SMA','line':'main','params':{'period':3,'stddev':1e-5},'scale':1.0}}]},200)
        call('POST','/{id}/copy',None,200)
        call('PUT','/missing',plan,404)
        call('POST','/missing/copy',None,404)
        for changes in [{'periods':['3m']},{'join':'bad'},{'scope':{'market':'HK'}},{'lookback':99},{'rules':[]}]:
            call('PUT','/{id}',{**plan,**changes},422)
        for rule in [{'op':'bad'},{'period':'3m'},{'temporal':'other'},{'temporal':'count','window':1,'min_count':2},
                     {'min_count':2,'max_count':1},{'left':{'name':'SMA','line':'bad'}},
                     {'left':{'name':'unknown'}},{'right':{'name':'NUMBER','scale':100001}},
                     {'left':{'name':'SMA','line':'main','params':{'period':1.5}}}]:
            call('PUT','/{id}',{**plan,'rules':[{**plan['rules'][0],**rule}]},422)
        hourly={'name':'HOURLY_RVOL','line':'同小时量比'}
        for market,period,override,status in [('US','1d','60m',422),('CN','1d',None,422),('CN','1d','60m',200)]:
            rule={**plan['rules'][0],'left':hourly,'period':override}
            call('PUT','/{id}',{**plan,'periods':[period],'scope':{'market':market},'rules':[rule]},status)
        call('PUT','/{id}',{**plan,'live':'false','lookback':'4','ignored':True},200)
        for path,ident in zip([legacy,database],ids,strict=True):
            with sqlite3.connect(path) as db:
                assert db.execute('SELECT version FROM scan_plans WHERE id=?',(ident,)).fetchone()==(4,)
                raw=json.loads(db.execute('SELECT payload FROM scan_plans WHERE id=?',(ident,)).fetchone()[0])
                raw['legacy']={'说明':'保留原始字段','precision':2**92}
                db.execute('UPDATE scan_plans SET payload=? WHERE id=?',(json.dumps(raw,ensure_ascii=False),ident))
        call('POST','/{id}/copy',None,200)
        for path, ident in zip([legacy,database],ids,strict=True):
            with sqlite3.connect(path) as db:
                raw=json.loads(db.execute('SELECT payload FROM scan_plans WHERE id=?',(ident,)).fetchone()[0])
                del raw['rules'][0]['right']['value']
                db.execute('UPDATE scan_plans SET payload=? WHERE id=?',(json.dumps(raw),ident))
        call('POST','/{id}/copy',None,422)
    return count


def compare_scan_results(old,new,original,database,trusted):
    service=original.scan_service
    paths={Path(original.DB),database}
    count=0
    workspace={'markets':{
        'US':{'groups':[{'id':'radar-favorites','symbols':['US.Z','US.A']},{'id':'g','symbols':['US.A','US.K']}]},
        'CN':{'groups':[{'id':'radar-favorites','symbols':['SH.9','SZ.1']},{'id':'g','symbols':['SZ.2']}]}}}
    def compare(ident,expected,query='',status=200):
        nonlocal count
        for prefix,headers in [('/api/scanner',trusted),('/api/v1',{'Authorization':'Bearer fixture-reader'})]:
            path=f'{prefix}/plans/{ident}/results'+query
            replies=[client.get(path,headers=headers) for client in (old,new)]
            assert all(r.status_code==status for r in replies),(path,[(r.status_code,r.text[:200]) for r in replies])
            assert replies[0].content==replies[1].content,(path,[r.text[:1300] for r in replies])
            for k,v in expected.items():
                assert replies[0].json()[k]==v,(path,k,v,replies[0].text[:400])
            count+=1

    def write(sql,values):
        for path in paths:
            with sqlite3.connect(path) as db:
                db.execute(sql,values)
    write("INSERT OR REPLACE INTO settings VALUES('workspace',?)",(json.dumps(workspace),))
    compare('no-results-plan',{},status=404)
    compare('no-results-plan',{},'?max_age_seconds=-1',422)
    for i,scope in enumerate(({'kind':'all'}, {'kind':'groups','groups':['CN:g','US:g','US:g']},
                              {'kind':'favorites','market':'CN'},{'market':'US'},
                              {'kind':'symbols','symbols':['US.X','US.A','US.X'],'selection':'unused',
                               'label':'中文😀','wide':2**90,'settings':{'z':1e-5,'a':-0.0}})):
        ident=f'contract-results-{i}'
        plan={'id':ident,'version':19,'periods':['1d','60m','1d'] if i%2 else ['1d'],'scope':scope,
              'rules':[{'name':'任意名','op':'gt','period':'120m' if i==2 else None,
                        'left':{'name':'MACD' if i%2 else 'PRICE','line':'顶部钝化' if i%2 else 'close'},
                        'right':{'name':'CHIEF_RESONANCE' if i==3 else 'NUMBER','value':i+1.0}}]}
        write('INSERT OR REPLACE INTO scan_plans VALUES(?,?,?,?)',(ident,19,json.dumps(plan),1))
        compare(ident,{'status':'not_started','plan_version':19})
        signature=service.fingerprint(plan)
        finished=4102444800
        row={'id':'completed-'+ident,'status':'completed','created':finished-3,'finished':finished,'total':2,'done':2,
             'results':[{'symbol':'US.Z','status':'matched'},{'status':'failed'},{'status':'ok'}],
             'reuse_before':finished+1,'fingerprint':signature,'failures':[]}
        def save(job):
            write('INSERT OR REPLACE INTO scan_jobs VALUES(?,?,?)',(job['id'],json.dumps(job),1))
        save(row)
        compare(ident,{'job_id':row['id'],'fresh':True,'age_seconds':0,'result_complete':True,
                       'results':[{'symbol':'US.Z','status':'matched'}]},'?max_age_seconds=0')
        frozen={**row,'id':'frozen-'+ident,'fingerprint':'other','plan':plan,'created':finished-2,
                'monitor_snapshot':{'follow_watchlists':False},'market_feed':service.feed_identity(),
                'timing_version':service.timing_version(plan),'excluded_markets':['CN'],'reuse_before':1}
        save(frozen)
        compare(ident,{'job_id':frozen['id'],'fresh':False,'result_complete':False})
        for change in [{'market_feed':'changed'},{'timing_version':2},{'monitor_snapshot':{'follow_watchlists':True}},
                       {'plan':{**plan,'version':20}}]:
            save({**frozen,**change})
            compare(ident,{'job_id':row['id']})
        write('DELETE FROM scan_jobs WHERE id=?',(frozen['id'],))
        if scope.get('kind','all')!='symbols':
            write("UPDATE settings SET value=? WHERE key='workspace'",('{}',))
            compare(ident,{'status':'not_started'})
            write("UPDATE settings SET value=? WHERE key='workspace'",(json.dumps(workspace),))
        save({**row,'status':'partial'})
        compare(ident,{'fresh':False,'result_complete':False},'?max_age_seconds=604800')
        compare(ident,{},'?max_age_seconds=bad',422)
    return count


def compare_review(old,new,legacy,database,trusted):
    prefix='/api/v1/review/'
    auth={'Authorization':'Bearer review-fixture-reader'}
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            db.execute('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,0,0)',('review-test',
                       hashlib.sha256(b'review-fixture-reader').hexdigest(),'fixture','["review:read"]'))
    count=0
    def compare(path,headers):
        nonlocal count
        a,b=(c.get(path,headers=headers) for c in (old,new))
        assert (a.status_code,a.json())==(b.status_code,b.json()),(path,a.status_code,b.status_code,a.text[:180],b.text[:180])
        for name in (*HEADERS,'www-authenticate'):
            assert a.headers.get(name)==b.headers.get(name),(path,name)
        count+=1
        return a
    for headers in ({},trusted,{'Authorization':'Bearer fixture-reader'},auth):
        for method in ('dashboard?market=US&day=2024-02-29','rules?market=US','days?market=CN',
                       'weeks/2024-02-01?market=US','days/2024-02-30?market=US'):
            compare(prefix+method,headers)
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            assert db.execute('SELECT count(*) FROM review_rules').fetchone()[0]==12
            db.execute("UPDATE review_rules SET active=0 WHERE id='us-default-1'")
            for market in ('US','CN'):
                symbol='US.SPY' if market=='US' else 'SH.600000'
                for i,day in enumerate(['2024-02-22','2024-02-27','2024-02-29','2024-03-01','2024-03-05']):
                    entry={'market':market,'day':day,'revision':i+1,'traded':bool(i%2),'symbols':[{'symbol':symbol,'name':'股票'}],
                           'violations':[{'id':market.lower()+'-default-1','title':'历史标题'}] if i%2 else [],
                           'reason':f'成交 [[{symbol}]]','context':f'[[{symbol}|首选]]','lesson':'检查','plan':'','legacy':2**94}
                    db.execute('INSERT OR REPLACE INTO review_days VALUES(?,?,?)',(market,day,json.dumps(entry)))
                for week in ('2024-02-19','2024-02-26'):
                    data={'week':week,'market':market,'focus_rule_id':'us-default-1','revision':1,'summary':'一周','action':'记录'}
                    db.execute('INSERT OR REPLACE INTO review_weeks VALUES(?,?,?)',(market,week,json.dumps(data)))
    for market in ('CN','US'):
        for day in ('2000-01-01','2024-02-29','2024-03-01','2099-12-31','2024-02-30','1999-12-31','20240229'):
            path=f'dashboard?market={market}&day={day}'
            compare('/api/review/'+path,trusted)
            compare('/api/review/'+path,{})
            compare(prefix+path,auth)
            compare(prefix+f'weeks/{day}?market={market}',auth)
            compare(prefix+f'days/{day}?market={market}',auth)
        for path in ('rules','rules?active=off','rules?active=t','rules?active=bad','days','days?limit=1','days?limit=2&before=2024-03-01',
                     'days?start=2024-02-27&end=2024-02-29','days?start=2024-03-01&end=2024-02-20',
                     'days?limit=0','days?limit=1.0','days?before=bad'):
            compare(prefix+path+('&' if '?' in path else '?')+'market='+market,auth)
    for path in ('days','days?market=xx','dashboard?day=bad','rules?market=','weeks/2024-02-29'):
        compare(prefix+path,auth)
    return count


def compare_ledger(old,new,legacy,database,trusted):
    reader={'Authorization':'Bearer review-fixture-reader'}
    plan,fill='a'*32,'b'*32
    date='2026-10-05T12:01:35.000000+00:00'
    count=0
    def check(route,headers):
        nonlocal count
        a,b=(c.get(route,headers=headers) for c in (old,new))
        av,bv=a.json(),b.json()
        if 'exported_at' in av:
            assert abs(av.pop('exported_at')-bv.pop('exported_at'))<10
        assert (a.status_code,av)==(b.status_code,bv),(route,a.status_code,b.status_code,str(av)[:120],str(bv)[:120])
        for key in ('content-type','cache-control','www-authenticate'):
            assert a.headers.get(key)==b.headers.get(key)
        count+=1
    for base,headers in [('/api/review/ledger/',trusted),('/api/v1/review/ledger/',reader)]:
        for path in ('opend','broker'):
            for query in ('','?market=US','?market=CN','?market=','?market=CN&market=US'):
                check(base+path+query,headers)
            check(base+path, {})
    check('/api/review/ledger/book?market=US',trusted)
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            for rev in (1,2):
                doc={'id':plan,'market':'US','symbol':'US.SPY','revision':rev,'updated_at':date,'side':'BUY',
                     'status':'active','summary':'计划','legacy':2**86+1}
                db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',('US',plan,'US.SPY',rev,date,json.dumps(doc)))
            order={'id':fill,'market':'US','account':'离线','code':'US.SPY','symbol':'US.SPY','at':date,
                   'kind':'stock','side':'BUY','qty':2.5,'price':5,'source':'manual','broker_id':None,
                   'plan_id':plan,'plan_revision':2,'expiry':None,'strike':None,'right':None}
            db.execute('INSERT INTO ledger_fills VALUES(?,?,?,?,?,?,?,?,NULL)',(fill,'US','离线','US.SPY','US.SPY',date,None,json.dumps(order)))
            db.execute('INSERT INTO ledger_accounts VALUES(?,?,?,?,?)',('US','离线',date,1,'fixture'))
            db.execute('INSERT INTO ledger_positions VALUES(?,?,?,?,?,?)',('US','离线','US.SPY','US.SPY',date,json.dumps({'code':'US.SPY','kind':'stock'})))
            for i in range(38):
                db.execute('INSERT INTO plan_fill_runs VALUES (?,?,?,?,?,?,?,?)',
                           (f'{i:032x}', 'CN' if i%5==0 else 'US', 'US.QQQ' if i%3==0 else 'US.SPY',
                            'local', f'2024-01-01T00:00:{i:02}+00:00' if i<37 else '2999-01-01T00:00:00+00:00',
                            None, 'success' if i%4==0 else 'running','离线'))
            for i,day in enumerate(['2026-10-05','2026-10-06','2026-10-07']):
                db.execute('INSERT INTO ledger_plan_daily VALUES(?,?,?,?)',('US',plan,day,json.dumps({'day':day,'closed':True})))
                db.execute('INSERT INTO ledger_plan_bars VALUES(?,?,?,?,?,?)',('US',plan,200+i,day,0,json.dumps({'close_time':200+i})))
            db.execute('INSERT INTO ledger_plan_daily_status VALUES(?,?,?,?,?)',('US',plan,'2026-10-08',date,''))
            db.execute('INSERT INTO review_ledger_refs VALUES(?,?,?,?,?)',('US','day','2026-10-05','plan',plan))
            db.execute('INSERT INTO review_ledger_refs VALUES(?,?,?,?,?)',('US','week','2026-10-05','fill',fill))
    for root,auth in [('/api/review/',trusted),('/api/v1/review/',reader)]:
        for path in ['ledger/autofill/history','ledger/autofill/history?symbol=US.SPY',
                     'ledger/autofill/history?symbol=','ledger/autofill/history?symbol=ABC',
                     'ledger/autofill/history?request_id='+f'{1:032x}',
                     'ledger/autofill/history?symbol=US.QQQ&request_id='+f'{1:032x}',
                     'ledger/autofill/history?request_id=bad',
                     'export','ledger/book','ledger/book?symbol=US.BRK-B','ledger/book?symbol=US.AAPL260101C123',
                     'ledger/book?symbol=US.SPY','ledger/book?symbol=','ledger/book?kind=option','ledger/book?kind=bad',
                     'ledger/book?limit=1&offset=1','ledger/book?limit=0','ledger/book?offset=-1',
                     'ledger/plans/'+plan,'ledger/plans/missing','ledger/fills/'+fill,'ledger/fills/missing',
                     'ledger/backlinks?kind=plan&id='+plan,'ledger/backlinks?kind=fill&id='+fill,
                     'ledger/backlinks?kind=fill&id='+plan,'ledger/backlinks?kind=plan&id=invalid',
                     'ledger/plans/'+plan+'/bars?limit=1&before=202','ledger/plans/'+plan+'/bars?before=0',
                     'ledger/plans/'+plan+'/daily?limit=1&before=2026-10-07','ledger/plans/'+plan+'/daily?before=2024-02-30',
                     'ledger/plans/missing/daily','ledger/plans/missing/bars']:
            check(root+path+('&' if '?' in path else '?')+'market=US',auth)
        check(root+'ledger/book?market=CN&symbol=BJ.430047',auth)
        check(root+'ledger/book?market=US',{})
    return count


def compare_ledger_edits(old,new,legacy,database,trusted):
    writer={'Authorization':'Bearer ledger-fixture-write'}
    plan,manual,broker='a'*32,'b'*32,'c'*32
    unused='d'*32
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            db.execute('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,0,0)',('ledger-edit',
                       hashlib.sha256(b'ledger-fixture-write').hexdigest(),'fixture','["review:write"]'))
            row=json.loads(db.execute('SELECT value FROM ledger_fills WHERE id=?',(manual,)).fetchone()[0])
            row.update(revision=1,review=None,plan_id=None,plan_snapshot=None,broker_status='OK')
            db.execute('UPDATE ledger_fills SET value=? WHERE id=?',(json.dumps(row),manual))
            peer={**row,'id':broker,'broker_id':'receipt','source':'opend'}
            db.execute('INSERT INTO ledger_fills VALUES(?,?,?,?,?,?,?,?,NULL)',(broker,'US',peer['account'],peer['symbol'],peer['code'],peer['at'],'receipt',json.dumps(peer)))
            doc={'market':'CN','symbol':'SH.600000','revision':1,'id':unused,'status':'active','updated_at':row['at'],'side':'BUY'}
            db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',('CN',unused,doc['symbol'],1,row['at'],json.dumps(doc)))
    count=0
    def check(method,route,body,headers,market='US',status=None):
        nonlocal count
        a,b=(client.request(method,route+'?market='+market,json=body,headers=headers) for client in (old,new))
        assert (a.status_code,a.json())==(b.status_code,b.json()),(method,route,a.status_code,b.status_code,a.text[:250],b.text[:250])
        assert status is None or status==a.status_code,(route,status,a.status_code,a.text[:180])
        for key in (*HEADERS,'www-authenticate'):
            assert a.headers.get(key)==b.headers.get(key),(route,key)
        with sqlite3.connect(legacy) as first, sqlite3.connect(database) as second:
            for table in ('ledger_fills','ledger_plans','ledger_requests','review_ledger_refs'):
                sql=f'SELECT * FROM {table} ORDER BY rowid'
                assert first.execute(sql).fetchall()==second.execute(sql).fetchall(),(method,route,table)
        count+=1
    desk='/api/review/ledger/'
    api='/api/v1/review/ledger/'
    link='plans/'+plan+'/fills/'+manual
    note='fills/'+manual+'/review'
    record={'revision':4,'execution':' 按计划 ','quality':' 清楚 ','note':'  继续观察  '}
    check('DELETE',desk+'plans/'+unused,None,dict(trusted,Origin='https://external.test'),'CN',403)
    check('DELETE',api+'plans/'+unused,None,{'Authorization':'Bearer review-fixture-reader'},'CN',403)
    check('DELETE',desk+'plans/'+unused,None,trusted,'CN',200)
    check('DELETE',api+'plans/'+unused,None,writer,'CN',404)
    check('PUT',desk+link,{'revision':1},trusted,status=200)
    check('PUT',api+link,{'revision':1},writer,status=409)
    check('DELETE',api+link,{'revision':2},writer,status=200)
    check('DELETE',desk+link,{'revision':3},trusted,status=409)
    check('PUT',api+link,{'revision':3},writer,status=200)
    check('PUT',api+note,{**record,'group_ids':[broker],'group_revisions':{broker:1}},writer,status=200)
    check('PUT',desk+note,record,trusted,status=409)
    check('PUT',desk+note,{**record,'revision':5,'group_ids':[],'group_revisions':{broker:1}},trusted,status=409)
    check('PUT',desk+note,{**record,'revision':5,'group_ids':[],'group_revisions':{broker:2}},trusted,status=200)
    check('POST',api+'reconcile',{'manual_id':'missing','broker_fill_id':broker},writer,status=404)
    check('POST',desk+'reconcile',{'manual_id':manual,'opend_id':broker},trusted)
    check('DELETE',api+'plans/'+plan,None,writer,status=409)
    return count


def compare_plans(old, new, legacy, database, trusted):
    clients = (old, new)
    paths = (legacy, database)
    writer = {'Authorization': 'Bearer ledger-fixture-write'}
    basic = {'symbol': 'US.SPY', 'period': '5m', 'side': 'BUY', 'trigger': ' 放量突破 '}
    conditions = []
    for kind in ('SIXPULSE', 'SMA', 'EMA', 'BBI', 'VWAP', 'BOLL', 'RSI', 'PRICE', 'MACD', 'TREND'):
        c = {'id': kind.lower(), 'period': '15m', 'source': kind,
             'signal': {'MACD': 'bullish', 'SIXPULSE': 'reds'}.get(kind, 'above')}
        if kind == 'TREND':
            c['params'] = {'time1': 80, 'price1': 1.25, 'time2': 160, 'price2': 2}
        if kind == 'BOLL':
            c.update(line='mid', params={'stddev': 1.5})
        if kind == 'SMA':
            c.update(params={'period': 2.0}, threshold=7)
        conditions.append(c)
    details = {'entry': {'join': 'any', 'items': conditions}, 'exit_note': ' 出场 ',
               'risk': {'qty': 3, 'defense_reference': {'condition': conditions[1], 'period': '1d', 'label': ' 支撑 '}},
               'levels': {'platform_low': 1.25, 'platform_high': 4},
               'references': [{'price': 0.01, 'period': '1m', 'bar_time': 0, 'label': '昨收'}]}
    count = 0
    def dumps(data):
        return json.dumps(data, ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False)
    def check(method, body, status, ids=(None, None), market='US', agent=False):
        nonlocal count
        replies, records = [], []
        for client, path, ident in zip(clients, paths, ids):
            route = ('/api/v1' if agent else '/api') + '/review/ledger/plans'
            if ident is not None:
                route += '/' + ident
            res = client.request(method, route, params={'market': market}, json=body, headers=writer if agent else trusted)
            assert res.status_code == status, (route, status, res.status_code, res.text[:600])
            value = res.json()
            records.append(value)
            if status == 200:
                ident = value['id']
                assert re.fullmatch('[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}', ident)
                history = value['history']
                assert value == {**history[-1], 'history': history}
                with sqlite3.connect(path) as db:
                    versions = db.execute('SELECT revision,effective,value FROM ledger_plans WHERE id=? ORDER BY revision', (ident,)).fetchall()
                    assert len(versions) == len(history)
                    for (revision, stamp, raw), row in zip(versions, history):
                        assert (revision, stamp, raw) == (row['revision'], row['updated_at'], dumps(row))
                        assert row['created_at'] == history[0]['updated_at']
                        assert re.fullmatch(r'[0-9-]{10}T[0-9:]{8}\.[0-9]{6}\+00:00', stamp)
                    if body.get('request_id'):
                        receipt = db.execute('SELECT fingerprint,record_id FROM ledger_requests WHERE market=? AND kind=? AND request_id=?',
                                             (market, 'plan' if method == 'POST' else 'plan-edit', body['request_id'].strip())).fetchone()
                        version = history[0 if method == 'POST' else body['revision']]
                        fields = {k:v for k,v in version.items() if k not in ('id','market','revision','updated_at','created_at')}
                        if 'details' not in body:
                            fields.pop('details', None)
                        if method == 'PUT':
                            fields.update(revision=body['revision'], id=ident)
                        assert receipt == (hashlib.sha256(dumps(fields).encode()).hexdigest(), ident)
                value = [{k:v for k,v in row.items() if k not in ('id','updated_at','created_at')} for row in history]
            replies.append((value, tuple(res.headers.get(k) for k in HEADERS)))
        assert replies[0] == replies[1], (method, body, replies)
        count += 1
        return records
    body = {**basic, 'details': details, 'request_id': ' journal-plan '}
    records = check('POST', body, 200)
    ids = tuple(row['id'] for row in records)
    assert check('POST', body, 200, agent=True) == records
    check('POST', {**body, 'stop': 15}, 409)
    edit = {**basic, 'trigger': '移动保护', 'revision': 1, 'request_id': 'edit-plan'}
    updated = check('PUT', edit, 200, ids, agent=True)
    assert all(row['details']['entry_note'] == edit['trigger'] for row in updated)
    assert check('PUT', edit, 200, ids) == updated
    assert check('POST', body, 200) == updated
    check('PUT', {**edit,'trigger':'修订'}, 409, ids)
    check('PUT', {**edit,'request_id':None}, 409, ids)
    check('PUT', {**edit,'revision':2,'request_id':None,'side':'SELL'}, 422, ids)
    check('PUT', {**edit,'revision':2,'request_id':None,'details':None}, 200, ids)
    for key, extra in [('absent',{}),('null',{'details':None}),('defaults',{'details':{}}),
                       ('explicit',{'details':{'tracking_period':None,'strategy':'indicator','structure_mode':'manual','risk':{'defense_reference':None}}})]:
        check('POST', {**basic, **extra, 'request_id':key}, 200)
    check('POST', {**basic,'details':{'strategy':'limit_up'},'request_id':'limit-up'}, 422)
    check('POST', {**basic,'symbol':'SH.600000','details':{'strategy':'limit_up'},'request_id':'limit-up'}, 200, market='CN')
    check('POST', {**body,'symbol':'US.A260101C10'}, 422)
    check('POST', {**body,'details':{'entry':{'items':conditions},'exit':{'items':[conditions[0]]}}}, 422)
    return count


def compare_imports(old, new, legacy, database, trusted):
    writer = {'Authorization':'Bearer ledger-fixture-write'}
    account = 'offline-import'
    stock = {'symbol':'US.SPY','code':'US.SPY','kind':'stock'}
    option = {**stock,'kind':'option','code':'US.SPY1261016C00500000','expiry':'2026-10-16','strike':500,'right':'C'}
    domestic = {'symbol':'SH.600000','code':'SH.10000001','kind':'option','expiry':'2026-10-16','strike':3.75,'right':'P'}
    fill = {'side':'BUY','at':'2026-10-15T09:31:02.000045-04:00','qty':2,'price':1.25,
            'request_id':'offline-1','source':'screenshot','account':account,'manual_confirm':True}
    count = 0
    def check(endpoint, body, status, market='US', agent=False):
        nonlocal count
        results = []
        for client,path in ((old,legacy),(new,database)):
            base = '/api/v1' if agent else '/api'
            res = client.post(base+'/review/ledger/'+endpoint, params={'market':market}, json=body, headers=writer if agent else trusted)
            assert res.status_code == status, (body, status, res.status_code, res.text[:300])
            data = res.json()
            with sqlite3.connect(path) as db:
                if endpoint=='fills' and status==200:
                    ident = data.pop('id')
                    assert re.fullmatch('[0-9a-f]{12}4[0-9a-f]{3}[89ab][0-9a-f]{15}',ident)
                    raw, = db.execute('SELECT value FROM ledger_fills WHERE id=?',(ident,)).fetchone()
                    fields = {k:v for k,v in json.loads(raw).items() if k not in ('broker_status','market','revision','id','plan_snapshot','review')}
                    fields['plan_id'] = body.get('plan_id')
                    raw = json.dumps(fields, ensure_ascii=False, sort_keys=True, separators=(',',':'))
                    receipt = db.execute("SELECT fingerprint,record_id FROM ledger_requests WHERE market=? AND kind='fill' AND request_id=?",(market,body['request_id'])).fetchone()
                    assert receipt == (hashlib.sha256(raw.encode()).hexdigest(),ident)
                tables = ('ledger_accounts','ledger_positions','ledger_snapshot_receipts')
                snapshot = [db.execute(f'SELECT * FROM {table} WHERE account=? ORDER BY rowid',(account,)).fetchall() for table in tables]
            results.append((data,tuple(res.headers.get(k) for k in HEADERS),snapshot))
        assert results[0] == results[1], (body,results)
        count += 1
        return results[0][0]
    record = {**fill,**option,'broker_id':'receipt-opt'}
    first = check('fills',record,200)
    assert first['at']=='2026-10-15T13:31:02.000045+00:00'
    assert first==check('fills',{**record,'at':first['at']},200,agent=True)
    check('fills',{**record,'qty':3},409)
    check('fills',{**record,'request_id':'other'},200)
    check('fills',{**record,'request_id':'mismatch','qty':3},409)
    check('fills',{**record,'manual_confirm':False},422)
    check('fills',{**record,'code':'US.Q261016C00500000'},422)
    check('fills',{**record,'right':'P'},422)
    check('fills',{**record,'qty':1.5},422)
    check('fills',{**record,'strike':None},422)
    check('fills',{**fill,**stock,'code':'US.QQQ'},422)
    check('fills',{**fill,**stock,'plan_id':'missing','request_id':'missing-plan'},404)
    check('fills',{**fill,**stock,'plan_id':'','request_id':'empty-plan'},200)
    check('fills',{**fill,**domestic,'manual_confirm':False},200,'CN')
    check('fills',{**fill,**domestic,'code':'BJ.12345678'},422,'CN')
    positions = {'account':account,'as_of':fill['at'],'complete':False,'rows':[{**stock,'qty':-0.5,'cost':0},{**option,'qty':-2}]}
    check('positions',positions,200)
    assert check('positions',{**positions,'rows':positions['rows'][::-1]},200,agent=True)['status']=='already_imported'
    check('positions',{**positions,'rows':[positions['rows'][0]]*2},422)
    check('positions',{**positions,'rows':[{**option,'qty':3}]},409)
    check('positions',{**positions,'as_of':'2026-10-14T18:00:00Z'},409)
    check('positions',{**positions,'complete':True},200)
    check('positions',{**positions,'as_of':'2026-10-16T18:00:00Z','rows':[{**stock,'qty':0}],'source':'manual'},200)
    check('positions',{**positions,'as_of':'2026-10-17T18:00:00Z','complete':True,'rows':[]},200)
    check('positions',{**positions,'rows':[{**domestic,'qty':2,'cost':-1}]},200,'CN')
    return count


def compare_review_edits(old,new,legacy,database,trusted):
    write={'Authorization':'Bearer review-fixture-writer'}
    read={'Authorization':'Bearer review-fixture-reader'}
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            db.execute('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,0,0)',('review-edit',
                       hashlib.sha256(b'review-fixture-writer').hexdigest(),'fixture','["review:write"]'))
    count=0
    def without_clock(data):
        if isinstance(data,dict) and 'updated' in data:
            assert abs(data['updated']-time.time())<60
            data={**data,'updated':0}
        return data
    def check(method,path,body,headers,status=None):
        nonlocal count
        a,b=(c.request(method,path,json=body,headers=headers) for c in (old,new))
        assert (a.status_code,without_clock(a.json()))==(b.status_code,without_clock(b.json())),(method,path,a.status_code,b.status_code,a.text[:180],b.text[:180])
        assert status is None or status==a.status_code,(method,path,status,a.status_code,a.text[:180])
        for name in ('content-type','cache-control','www-authenticate'):
            assert a.headers.get(name)==b.headers.get(name)
        count+=1
        return a
    def rows(path):
        with sqlite3.connect(path) as db:
            entries=[(k,without_clock(json.loads(value))) for table,k in [('review_days','day'),('review_weeks','week')]
                     for value, in db.execute(f"SELECT value FROM {table} WHERE market='US' AND {k} BETWEEN '2026-10-01' AND '2026-10-31' ORDER BY {k}")]
            refs=db.execute("SELECT * FROM review_ledger_refs WHERE day LIKE '2026-10%' ORDER BY market,journal_kind,day,kind,record_id").fetchall()
            return entries,refs
    def same_state():
        assert rows(legacy)==rows(database)
    for root,identity in [('/api/review/',trusted),('/api/v1/review/',write)]:
        rule=root+'rules/us-default-1?market=US'
        check('PUT',rule,{},identity,422)
        if root=='/api/review/':
            check('PUT',rule,{},dict(trusted,Origin='https://foreign.test'),403)
        else:
            check('PUT',rule,{},read,403)
        check('PUT',rule,{'revision':19,'active':False,'title':' 复盘 '},identity,409)
        check('PUT',root+'rules/missing?market=CN',{'revision':1,'active':True,'title':'复盘'},identity,404)
        check('POST',root+'rules?market=CN',{'title':'   '},identity,422)
        check('POST',root+'rules?market=CN',{'title':'下单前写好交易计划'},identity,409)
    rule='/api/review/rules/us-default-1?market=US'
    check('PUT',rule,{'title':' 快捷规则 ','active':True,'revision':1},trusted,200)
    check('PUT',rule,{'title':'旧标签页','active':True,'revision':1},trusted,409)
    path='days/2026-10-15?market=US'
    entry={'traded':True,'violations':['us-default-1'],'symbols':[{'symbol':'us.spy','name':' 标普 '}],
           'lesson':'[[US.SPY|标普]] 和 [[US.MSFT]]','reason':'复核','plan':'检查风险'}
    check('PUT','/api/review/'+path,entry,trusted,200)
    same_state()
    for change in ({'revision':0,'plan':'stale'}, {'revision':1}, {'revision':1,'extra':False},
                   {'revision':1,'symbols':[{'symbol':'SZ.000001'}]}, {'revision':1,'violations':['missing']},
                   {'revision':1,'symbols':[{'symbol':'US.SPY'},{'symbol':'us.spy'}]}):
        check('PATCH','/api/v1/review/'+path,change,write)
        same_state()
    check('PATCH','/api/v1/review/'+path,{'revision':1,'lesson':'新记录','traded':False},write,200)
    check('PUT','/api/v1/review/'+path,{'revision':2,**entry},write,200)
    same_state()
    check('PATCH','/api/v1/review/days/2026-10-17?market=US',{'revision':0,'reason':'新增'},write,200)
    week='weeks/2026-10-15?market=US'
    check('PUT','/api/review/'+week,{'focus_rule_id':'cn-default-0'},trusted,422)
    check('PUT','/api/review/'+week,{'focus_rule_id':'us-default-1','summary':'小结'},trusted,200)
    check('PUT','/api/v1/review/'+week,{'revision':1,'action':'复核'},write,200)
    same_state()
    for root,headers in [('/api/review/',trusted),('/api/v1/review/',write)]:
        for record in ('days','weeks'):
            check('PUT',root+record+'/2025-02-29?market=CN',{'revision':0,**({'traded':True} if record=='days' else {})},headers,422)
    for client,db_path in ((old,legacy),(new,database)):
        issued=client.post('/api/v1/review/rules?market=US',headers=write,json={'title':' 自定义 '})
        record=issued.json()
        assert issued.status_code==200 and re.fullmatch('[0-9a-f]{32}',record['id'])
        assert record['title']=='自定义' and record['revision']==1 and record['active'] and abs(time.time()-record['created'])<60
        with sqlite3.connect(db_path) as db:
            assert db.execute('SELECT title,market FROM review_rules WHERE id=?',(record['id'],)).fetchone()==('自定义','US')
    return count


def compare_push_profiles(old, new, legacy, database, trusted):
    count = 0
    for populated in (False, True):
        if populated:
            for file in (legacy, database):
                with sqlite3.connect(file) as db:
                    for ident in ('z', 'a'):
                        item = {'id':ident, 'name':'名称'+ident, 'enabled':ident=='z', 'extra':{'large':2**95}}
                        db.execute("INSERT INTO notification_channels VALUES(?,?,?,0,0,'',0)",(ident,json.dumps(item),'fixture-private'))
        for path, headers in [('/api/scanner/push-profiles',trusted),('/api/v1/push-profiles',{}),
                              ('/api/v1/push-profiles',{'Authorization':'Bearer fixture-reader'})]:
            a,b = (client.get(path,headers=headers) for client in (old,new))
            assert (a.status_code,a.content)==(b.status_code,b.content) and b'fixture-private' not in b.content
            if populated and b.status_code == 200:
                assert [r['id'] for r in b.json()['items']]==['z','a']
            count += 1
    return count


def compare_watchlists(old, new, legacy, database, trusted):
    names = [('disabled','catalog','US.MSFT','微软'),('disabled','names','US.MSFT','微软公司'),
             ('disabled','catalog','SH.600000','浦发'),('disabled','names','SZ.000001','平安'),
             ('disabled','history','US.AAPL','wrong capability'),('opend','names','US.MSFT','wrong feed')]
    for path in (legacy, database):
        with sqlite3.connect(path) as db:
            db.execute('CREATE TABLE IF NOT EXISTS scan_symbol_labels(source TEXT, capability TEXT, symbol TEXT, name TEXT, PRIMARY KEY(source,capability,symbol))')
            db.executemany('INSERT OR REPLACE INTO scan_symbol_labels VALUES(?,?,?,?)', names)
    group = {'id':'收藏','market':'old','_sa_private':False,'symbols':['US.MSFT','US.SPY'],'huge':2**198}
    workspaces = ({}, {'groups':[group,group]}, {'markets':{'CN':{'groups':[{'id':'cn','name':'股票'}]},
                  'US':{'groups':[group]}, 'archived':{'groups':[{'id':'old'}]}}},
                  {'markets':{'US':{'groups':[{}]}}})
    count = 0
    for workspace in workspaces:
        for path in (legacy,database):
            with sqlite3.connect(path) as db:
                db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)',('workspace',json.dumps(workspace)))
        for prefix, headers in (('/api/v1',{'Authorization':'Bearer fixture-reader'}),('/api/scanner',trusted)):
            for query in ('','?market=US','?market=CN','?market=','?market=cn','?market=US&market=CN'):
                path = prefix+'/watchlists'+query
                a,b=(client.get(path,headers=headers) for client in (old,new))
                assert (a.status_code,a.content)==(b.status_code,b.content),(path,a.content,b.content)
                for name in HEADERS:
                    assert a.headers.get(name)==b.headers.get(name),(path,name)
                count += 1
    return count


def compare_tokens(old, new, legacy, database):
    root = '/api/v1/tokens'
    admin = {'Authorization':'Bearer fixture-admin'}
    count = 0

    def compare(method, path, headers, raw=None):
        nonlocal count
        a,b = (client.request(method,path,headers=headers,content=raw) for client in (old,new))
        assert (a.status_code,a.content)==(b.status_code,b.content),(method,path,a.status_code,b.status_code)
        for key in (*HEADERS,'www-authenticate'):
            assert a.headers.get(key)==b.headers.get(key),(path,key)
        count += 1

    for headers in ({}, {'Authorization':'Bearer fixture-reader'}, {'Authorization':'Bearer fixture-missing'},admin):
        compare('GET',root,headers)
        compare('DELETE',root+'/missing',headers)
        for raw in (b'null',b'{',b'[]',b'{"scopes":[]}',b'{"scopes":"read"}',b'{"scopes":["bad"]}',
                    b'{"scopes":[1]}', b'{"unused":'+b'9'*4301+b'}'):
            compare('POST',root,dict(headers,**{'content-type':'application/json'}),raw)
    for body, name, grants in (({},'API',['read']),({'name':'四😀'*80,'scopes':['manage','read','manage']},'四😀'*50,['manage','read']),
            ({'name':123,'scopes':['tokens','review:read']},'123',['tokens','review:read'])):
        keys = []
        for client, db_path in ((old,legacy),(new,database)):
            created = client.post(root,headers=admin,json=body)
            assert created.status_code==200
            issued = created.json()
            assert list(issued)==['id','token','scopes'] and issued['scopes']==grants
            assert re.fullmatch('[0-9a-f]{32}',issued['id']) and re.fullmatch('[a-zA-Z0-9_-]{54}',issued['token'])
            with sqlite3.connect(db_path) as db:
                stored = db.execute('SELECT name,scopes,digest,created,revoked FROM scan_tokens WHERE id=?',(issued['id'],)).fetchone()
                assert stored[:3]==(name,json.dumps(grants),hashlib.sha256(issued['token'].encode()).hexdigest())
                assert abs(stored[3]-time.time()) < 30 and stored[4]==0
            token = {'Authorization':'Bearer '+issued['token']}
            assert client.get('/api/v1/plans',headers=token).status_code==(200 if 'read' in grants else 403)
            inventory = client.get(root,headers=admin)
            assert issued['token'] not in inventory.text and stored[2] not in inventory.text
            for _ in range(2):
                assert client.delete(root+'/'+issued['id'],headers=admin).json()=={'ok':True}
            assert client.get('/api/v1/plans',headers=token).status_code==401
            keys.append((db_path,issued['id']))
        # IDs, secrets and issuance clocks are intentionally independent in each service.
        for path,ident in keys:
            with sqlite3.connect(path) as db:
                db.execute('DELETE FROM scan_tokens WHERE id=?',(ident,))
    return count


def compare_scope_preview(old,new,legacy,database,trusted):
    workspace = {'markets':{
        'CN':{'groups':[{'name':'A股','id':'cn','symbols':['SZ.000001','SH.600000','SZ.000001']}]},
        'US':{'groups':[{'name':'收藏','id':'radar-favorites','symbols':['US.SPY','US.MSFT','US.SPY']},
                        {'name':'其它','id':'second','symbols':['US.MSFT','US.BRK.A','SH.600000']},
                        {'name':'收藏','id':'third','symbols':['US.MSFT']}]}}}
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)',('workspace',json.dumps(workspace)))
    cases = [{}, {'market':'CN'},{'market':'US'}, {'market':None,'kind':'favorites'},
             {'market':'CN','kind':'favorites'}, {'kind':'groups','groups':['US:second','CN:cn']},
             {'kind':'groups','groups':['missing']},{'kind':'groups','groups':'US:third'},
             {'kind':'symbols','symbols':['US.BRK.A','US.MSFT','US.MSFT','SH.600000','SZ.BK01','US..']},
             {'kind':'symbols','market':'US','symbols':['SH.600000']}, {'kind':'symbols','symbols':['us.x']},
             {'kind':'symbols','market':'US','symbols':['wrong']},{'kind':'symbols','symbols':['US.','US.A']},
             {'kind':'symbols','symbols':['US.'+'A'*13]}, {'kind':'symbols','symbols':['SZ.LIST1234567890']},
             {'kind':'symbols','symbols':['SH.BK12345678901']}, {'kind':'symbols'}, {'kind':'unknown'},
             {'kind':None},{'market':''},{'market':False},{'kind':'members','symbols':[]},
             {'kind':'symbols','symbols':['US.'+str(i) for i in range(10000)]},
             {'kind':'symbols','symbols':['US.'+str(i) for i in range(10001)]}]
    count=0
    for base,allowed in (('/api/scanner',trusted),('/api/v1',{'Authorization':'Bearer fixture-manager'})):
        for body,headers in [({},{}),({}, {'Authorization':'Bearer fixture-reader'}), *((b,allowed) for b in cases)]:
            a,b=(client.post(base+'/scope-preview',json=body,headers=headers) for client in (old,new))
            assert (a.status_code,a.content)==(b.status_code,b.content),(base,body.get('kind'),a.status_code,b.status_code,a.content[:120],b.content[:120])
            for key in (*HEADERS,'www-authenticate'):
                assert a.headers.get(key)==b.headers.get(key),(base,key)
            count+=1
    return count


def compare_jobs(old,new,legacy,database,trusted):
    # Create jobs after scheduler startup. Exercise persisted state without submitting scans.
    statuses=['queued','completed','running','partial','failed','interrupted','cancelled','paused','pausing','cancelling']
    for path in (legacy,database):
        with sqlite3.connect(path) as db:
            for i,status in enumerate(statuses):
                ident='job-'+str(i)
                created=150.25+i//2
                market=['US','CN',None][i%3]
                job=dict(id=ident,status=status,created=created,finished=created+2.5,updated=200+i,
                         total=8,done=i,failures=[],results=[{'symbol':'US.SPY','status':'ok'}],
                         targets=['US.SPY','US.AAPL'],scope_snapshot={'old':True},monitor_snapshot={'name':'保留'})
                if i%2: job.update(monitor_id='fixture-monitor',push_audit_version=1)
                if i==6:job['monitor_id']='old-record'
                summary=dict(id=ident,status=status,created=created,finished=job['finished'],updated=200+i,
                             total=8,done=i+1,failure_count=i,market=market,phase='checkpoint',current_period='5m')
                if i%2:summary.update(monitor_id='fixture-monitor',push_audit_version=1)
                db.execute('INSERT INTO scan_jobs VALUES(?,?,?)',(ident,json.dumps(job),200+i))
                db.execute('INSERT INTO scan_job_history VALUES(?,?,?,?,?,?,?)',
                           (ident,created,300-i,status,market,'alpha' if i%2 else 'beta',json.dumps(summary)))
                db.execute('INSERT INTO scan_job_pending_results VALUES(?,?,?)',(ident,2,'{"symbol":"SH.600000","status":"failed"}'))
                db.execute('INSERT INTO scan_job_pending_results VALUES(?,?,?)',(ident,1,'{"symbol":"US.AAPL","status":"ok"}'))
            db.execute("INSERT INTO scan_requests VALUES('回执','fixture','job-1',0)")
            db.execute("INSERT INTO scan_run_signals VALUES('evt-0','job-1','matched')")
            db.execute("INSERT INTO scan_run_signals VALUES('evt-2','job-1','second')")
            db.execute("INSERT INTO notification_channels VALUES('chan',?,'',0,0,'',0)", (json.dumps({"name":"离线"}),))
            db.execute("""INSERT INTO notification_outbox
                          (id,channel_id,event_id,message,status,attempts,next_attempt,created,updated,error)
                          VALUES ('fixture-out','chan','evt-0','','sent',2,0,1,2,'')""")
    count=0
    def check(path,headers):
        nonlocal count
        a,b=(c.get(path,headers=headers) for c in (old,new))
        assert (a.status_code,a.content)==(b.status_code,b.content), (path,a.status_code,b.status_code,a.content[:1200],b.content[:1200])
        for name in (*HEADERS,'www-authenticate'):
            assert a.headers.get(name)==b.headers.get(name),(path,name)
        count+=1
    for base,headers in [('/api/scanner',trusted),('/api/v1',{'Authorization':'Bearer fixture-reader'})]:
        for i in range(len(statuses)):
            for suffix in ('','?summary=true','?summary=bad&summary=0'):
                check(f'{base}/jobs/job-{i}'+suffix,headers)
        for query in ['','?limit=1','?limit=3','?limit=4&cursor=153.25:job-6','?plan_id=beta',
                      '?market=US&include_mixed=true','?market=CN&include_mixed=off','?monitor_id=fixture-monitor',
                      '?status=queued','?status=failed','?market=XX','?limit=101','?limit=0','?limit=1.0',
                      '?include_mixed=bad','?cursor=broken','?cursor=-1:abc','?cursor=nan:x','?cursor=xy:z',
                      '?cursor=1_50.25:job-0','?cursor=10:','?monitor_id='+'m'*129]:
            check(base+'/jobs'+query,headers)
        check(base+'/jobs/missing',headers)
        check(base+'/jobs/job-1?summary=wrong',headers)
    for token in ('','Bearer fixture-reader','Bearer fixture-manager','Bearer fixture-revoked'):
        for ident in ('回执','nonexistent','x'*129):
            check('/api/v1/requests/'+ident,{'Authorization':token})
    return count


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', default=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'),
                        type=Path)
    args = parser.parse_args()
    if not args.reference:
        parser.error('provide the frozen V1 checkout')
    check(args.reference)
