"""Exercise the scoped agent routes on each TLS gateway with one local market upstream."""
import hashlib
import json
import re
import sqlite3
import time


def replay(client, database, inventory):
    records = []
    def request(method, path, *, credential='', data=None, status=None):
        headers = {'Origin':'https://agent.example', 'Idempotency-Key':'agent-fixture'}
        if credential:
            headers['Authorization'] = 'Bearer '+credential
        response = client.request(method,path,headers=headers,json=data)
        if status is not None:
            assert response.status_code==status,(method,path,response.status_code,response.text)
        return response

    def record(method, path, response, body):
        records.append((method,path,response.status_code,body,[response.headers.get(k) for k in
                        ('content-type','www-authenticate','cache-control','x-frame-options')]))

    for line in inventory.read_text().splitlines():
        if not line.startswith('| 看盘 |'):
            continue
        _,_,method,path,*_ = (field.strip() for field in line.split('|'))
        path = path.strip('`')
        if path.startswith('/api/v1/'):
            path = re.sub(r'\{(\w+)\}',lambda m:{'day':'2026-10-12','action':'start'}.get(m[1],'0'*32),path)
            response = request(method,path)
            assert response.status_code in (401,422),(method,path,response.status_code,response.text)
            record(method,path,response,response.content)

    def credential(name, scopes):
        value = 'local-fixture-'+name
        digest = hashlib.sha256(value.encode()).hexdigest()
        with sqlite3.connect(database) as db:
            db.execute('INSERT OR REPLACE INTO scan_tokens VALUES(?,?,?,?,0,0)', (name,digest,name,json.dumps(scopes)))
        return value

    reader = credential('review-reader',['review:read'])
    writer = credential('review-writer',['review:read','review:write'])
    with sqlite3.connect(database) as db:
        if db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='review_days'").fetchone():
            db.execute("DELETE FROM review_days WHERE market='US' AND day='2026-10-12'")
    day = '/api/v1/review/days/2026-10-12?market=US'
    start = time.time()
    for method,path,key,body,status in [
        ('PATCH',day,reader,{'revision':0,'plan':'复盘'},403),
        ('GET',day,reader,None,404),
        ('PATCH',day,writer,{'revision':0,'traded':False,'plan':'观察'},200),
        ('PATCH',day,writer,{'revision':0,'plan':'重复提交'},409),
        ('PATCH',day,writer,{'revision':1,'lesson':'继续观察'},200),
        ('GET',day,reader,None,200),
        ('PATCH','/api/v1/review/days/invalid?market=US',writer,{'revision':0,'plan':'x'},404),
        ('PATCH','/api/v1/review/days/2026-02-30?market=US',writer,{'revision':0,'plan':'x'},422),
    ]:
        response = request(method,path,credential=key,data=body,status=status)
        value = response.json()
        if 'updated' in value:
            assert start <= value['updated'] <= time.time()
            value['updated'] = '(write time)'
        record(method,path,response,value)
    with sqlite3.connect(database) as db:
        value, = db.execute("SELECT value FROM review_days WHERE market='US' AND day='2026-10-12'").fetchone()
    stored = json.loads(value)
    assert stored['revision']==2 and stored['plan']=='观察' and stored['lesson']=='继续观察'
    return records
