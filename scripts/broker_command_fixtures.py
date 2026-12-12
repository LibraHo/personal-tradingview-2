"""V1 and V2 exercise the same local simulated broker through the trade HTTP contract."""
import hashlib
import json
import re
import time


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

    def call(path, value=None, *, method='POST', overrides=None, expected=None):
        sent=time.time()
        r=client.request(method, '/api/trade/'+path, headers={**headers,**(overrides or {})}, json=value)
        if expected is not None:
            assert r.status_code==expected,(path,r.status_code,r.text)
        data=r.json()
        def normalized(obj):
            if isinstance(obj,list):
                return [normalized(i) for i in obj]
            if not isinstance(obj,dict):
                return obj
            result={}
            for key,field in obj.items():
                if key=='owner':
                    assert field==owner
                    result[key]='(session)'
                elif key=='preview_id':
                    assert re.fullmatch('[A-Za-z0-9_-]{32}',field)
                    result[key]='(preview)'
                elif key=='expires':
                    assert sent+19 <= field <= time.time()+20.01
                    result[key]='(preview expiry)'
                elif key=='created':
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
