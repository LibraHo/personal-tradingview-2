import json
import sqlite3
import tempfile
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
import unittest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from app.scan_api import install, issue_token
from app.scan_service import ScanService

class APITests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.path=Path(self.tmp.name)/'db'
        self.s=ScanService(SimpleNamespace(connect_db=self.db,status=lambda:{}),None);self.s.init()
        with self.db() as db:
            db.executescript('CREATE TABLE settings(key TEXT,value TEXT);CREATE TABLE symbol_names(symbol TEXT,name TEXT);')
            ws={'markets':{'US':{'groups':[{'id':'a','name':'甲','symbols':['US.AAPL']},{'id':'b','name':'乙','symbols':['US.AAPL','US.MSFT']}]}}}
            db.execute('INSERT INTO settings VALUES(?,?)',('workspace',json.dumps(ws)))
        self.app=FastAPI();install(self.app,self.s);self.client=TestClient(self.app)
        self.read=issue_token(self.db,'read',['read']);self.admin=issue_token(self.db,'admin',['read','manage','tokens'])
    def tearDown(self):self.client.close();self.tmp.cleanup()
    @contextmanager
    def db(self):
        db=sqlite3.connect(self.path);db.row_factory=sqlite3.Row
        try:
            with db:yield db
        finally:db.close()
    def headers(self,t):return {'Authorization':'Bearer '+t['token']}

    def test_event_filters_keep_the_last_visible_cursor_for_both_routes(self):
        filters = dict(monitor_id='m', symbol='US.AAPL', market='US', period='5m',
                       plan_id='p', confirmation='confirmed')
        with self.db() as db:
            for i, changes in enumerate(({}, {'confirmation':'preview'}, {'plan_id':'other'}, {})):
                event = {**filters, **changes, 'session_mode':'extended'}
                db.execute('INSERT INTO scan_events(event_id,monitor_id,symbol,payload) VALUES(?,?,?,?)',
                           (str(i), 'm', 'US.AAPL', json.dumps(event)))
        for url, headers in [('/api/scanner/events',{}), ('/api/v1/events',self.headers(self.read))]:
            recent = self.client.get(url, headers=headers, params=dict(filters, before=0, limit=1)).json()
            self.assertEqual((recent['next_cursor'], recent['has_more']), (4, True))
            older = self.client.get(url, headers=headers, params=dict(filters, before=4)).json()
            self.assertEqual([row['cursor'] for row in older['items']], [1])
            cleared = self.client.get(url, headers=headers, params=dict(filters, before=0, after=4)).json()
            self.assertEqual(cleared['items'], [])
            first = self.client.get(url, headers=headers, params=dict(filters, limit=1)).json()
            self.assertEqual((first['next_cursor'], first['has_more']), (1, True))
            self.assertIn('mode=extended', first['items'][0]['chart_url'])
            last = self.client.get(url, headers=headers, params=dict(filters, after=1)).json()
            self.assertEqual(([row['cursor'] for row in last['items']], last['has_more']), ([4], False))
            empty = self.client.get(url, headers=headers, params=dict(filters, after=4)).json()
            self.assertEqual(empty, {'items':[], 'has_more':False, 'next_cursor':4})
            self.assertEqual(self.client.get(url, headers=headers, params={'confirmation':'unknown'}).status_code, 422)

    def test_per_run_signal_routing_and_delivery_receipts(self):
        from app.notifications import Notifications
        notify = Notifications(self.db)
        notify.init()
        channel = notify.save({'name':'渠道','url':'https://chosen.test/push','enabled':True})
        plan = self.s.plan({'periods':['5m'],'scope':{'kind':'all','market':'US'},
                            'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}]})
        monitor = self.client.post('/api/scanner/monitors',json={'plan_id':plan['id'],'push_channel_ids':[channel['id']]}).json()
        job = dict(id='j1',monitor_id=monitor['id'],push_audit_version=1,status='completed',plan=plan,
                   created=100,done=1,total=1,results=[],failures=[])
        self.s.put('jobs',job)
        self.s.put('jobs',{**job,'id':'j2','created':101})
        self.s.put('jobs',{**job,'id':'manual','monitor_id':None})
        tick = dict(time=monitor['activated_at'],close_time=monitor['activated_at']+10,match=True,valid=True,confirmed=True)
        row = dict(symbol='US.AAPL',period='5m')
        self.s.record(monitor,plan,row,[tick],job_id='j1')
        self.s.record(monitor,plan,row,[tick],job_id='j2')
        self.assertEqual(row['signal_note'],'没有新的有效 K 线')
        notify.collect()
        def detail(ident):
            return self.client.get('/api/scanner/jobs/'+ident).json()['push_audit']
        first = detail('j1')['signals']
        self.assertEqual(len(first),1)
        self.assertEqual([d['status'] for d in first[0]['deliveries']],['pending'])
        with self.db() as db:
            db.execute("UPDATE notification_outbox SET status='failed',attempts=3,error='HTTP 503' WHERE event_id=?",(first[0]['event_id'],))
        delivery = detail('j1')['signals'][0]['deliveries'][0]
        self.assertEqual((delivery['status'],delivery['attempts'],delivery['error']),('failed',3,'HTTP 503'))
        self.assertEqual(detail('j2')['signals'],[])
        items = self.client.get('/api/scanner/jobs',params={'monitor_id':monitor['id']}).json()['items']
        self.assertEqual([(i['id'],i['push_counts']) for i in items],[('j2',{}),('j1',{'failed':1})])
        self.client.put('/api/scanner/monitors/'+monitor['id'],json={'push_channel_ids':[]}).raise_for_status()
        self.s.record(monitor,plan,{**row,'symbol':'US.MSFT'},[tick],job_id='j2')
        skipped = detail('j2')['signals'][0]
        self.assertEqual(skipped['reason'],'本监控没有绑定推送方案')
        self.assertEqual(skipped['deliveries'],[])
        legacy = {**job,'id':'legacy'}
        del legacy['push_audit_version']
        self.s.put('jobs',legacy)
        self.assertFalse(detail('legacy')['known'])

    def test_once_stops_on_first_committed_event_and_delivery_survives_restart(self):
        from concurrent.futures import ThreadPoolExecutor
        from unittest.mock import patch
        from app.notifications import Notifications
        notify=Notifications(self.db)
        notify.init()
        channel=notify.save({'name':'我的渠道','url':'https://chosen.test/push','enabled':True})
        plan=self.s.plan({'periods':['5m'],'scope':{'kind':'all','market':'US'},
                          'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}]})
        path='/api/scanner/monitors'
        body={'request_id':'e'*32,'plan_id':plan['id'],'push_channel_ids':[channel['id']],'validity':{'mode':'once'}}
        monitor=self.client.post(path,json=body).json()
        uri=path+'/'+monitor['id']
        self.assertEqual(monitor['validity_status'],'active')
        self.assertEqual(len(notify.records()),1)
        mark=monitor['activated_at']
        no_match={'time':mark,'close_time':mark+10,'match':False,'valid':True,'confirmed':True}
        point={**no_match,'time':mark+10,'close_time':mark+20,'match':True}
        def record(symbol, values):
            return self.s.record(monitor,plan,{'symbol':symbol,'period':'5m'},values)
        record('US.QQQ',[no_match])
        self.assertTrue(self.client.get(uri).json()['enabled'])
        with ThreadPoolExecutor(2) as workers:
            results=list(workers.map(lambda symbol: record(symbol,[no_match,point,{**point,'time':mark+20}]), ['US.SPY','US.QQQ']))
        self.assertEqual(sum(bool(result) for result in results),1)
        restarted=ScanService(self.s.main,None)
        restarted.init()
        restarted.record(monitor,plan,{'symbol':'US.MSFT','period':'5m'},[point])
        state=self.client.post(path,json=body).json()
        self.assertEqual(state['validity_status'],'triggered')
        self.assertFalse(state['enabled'])
        events=self.client.get('/api/scanner/events').json()['items']
        self.assertEqual([r['event_id'] for r in events],[state['triggered_event_id']])
        self.assertEqual(self.client.post(uri+'/start').status_code,409)
        self.assertEqual(self.client.put(uri,json={'enabled':True,'validity':{'mode':'once'}}).status_code,409)
        notify.init(recover=True)
        notify.collect()
        with patch('app.notifications.send_webhook'):
            notify.deliver_one()
            with self.db() as db:
                db.execute('UPDATE notification_channels SET last_attempt=0')
            notify.deliver_one()
        self.assertEqual([r['status'] for r in notify.records()],['accepted','accepted'])

    def test_expiry_boundary_and_intentional_extension(self):
        import time
        from unittest.mock import patch
        path='/api/scanner/stock-watches'
        deadline=int(time.time())+3600
        rule={'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}
        body={'symbol':'US.QQQ','request_id':'e'*32,'plan':{'rules':[rule],'periods':['5m']},
              'validity':{'mode':'until','expires_at':deadline}}
        monitor=self.client.post(path,json=body).json()
        uri='/api/scanner/monitors/'+monitor['id']
        point={'time':deadline-10,'close_time':deadline,'match':True,'valid':True,'confirmed':True}
        with patch('time.time',return_value=deadline):
            self.s.record(monitor,monitor['plan'],{'symbol':'US.QQQ','period':'5m'},[point])
            self.assertEqual(self.client.get('/api/scanner/events').json()['items'],[])
            state=self.client.post(path,json=body).json()
            self.assertFalse(state['enabled'])
            self.assertEqual(state['validity_status'],'expired')
            self.assertEqual(self.client.post(path,json={**body,'request_id':'f'*32}).status_code,422)
            self.assertEqual(self.client.post(uri+'/start').status_code,409)
            updated=self.client.put(uri,json={'validity':{'mode':'until','expires_at':deadline+3600}}).json()
            self.assertEqual(updated['validity_status'],'active')
            self.assertFalse(updated['enabled'])
            self.assertTrue(self.client.post(uri+'/start').json()['enabled'])
            self.s.record(monitor,monitor['plan'],{'symbol':'US.QQQ','period':'5m'},[point])
            self.assertEqual(self.client.get('/api/scanner/events').json()['items'],[])
        invalid=self.client.put(uri,json={'validity':{'mode':'until','expires_at':1}})
        self.assertEqual(invalid.status_code,422)
        self.assertIn('截止时间须晚于当前时间',invalid.text)

    def test_legacy_receipts_and_missing_validity_default_to_always(self):
        path='/api/scanner/stock-watches'
        rule={'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}
        body={'symbol':'US.QQQ','request_id':'e'*32,'plan':{'rules':[rule],'periods':['5m']}}
        stock=self.client.post(path,json=body).json()
        group_path='/api/scanner/monitors'
        group_body={'plan_id':stock['plan_id'],'request_id':'d'*32}
        group=self.client.post(group_path,json=group_body).json()
        for uri,request,original in ((path,body,stock),(group_path,group_body,group)):
            with self.db() as db:
                db.execute("UPDATE scan_monitors SET payload=json_remove(payload,'$.validity') WHERE id=?",(original['id'],))
            receipt=self.client.post(uri,json={**request,'validity':{'mode':'always'}}).json()
            self.assertEqual(receipt['id'],original['id'])
            self.assertEqual(receipt['validity'],{'mode':'always'})
            self.assertEqual(receipt['validity_status'],'active')
            self.assertEqual(self.client.post(uri,json={**request,'validity':{'mode':'once'}}).status_code,409)

    def test_creation_notifies_only_selected_channels_once(self):
        from app.notifications import Notifications, Rejected
        from unittest.mock import patch
        notify=Notifications(self.db)
        notify.init()
        chosen=notify.save({'name':'所选','url':'https://chosen.test/push','enabled':True})
        notify.save({'name':'其他','url':'https://other.test/push','enabled':True,'all_monitors':True})
        disabled=notify.save({'name':'已停用','url':'https://off.test/push','enabled':False})
        watch={'symbol':'US.QQQ','request_id':'c'*32,'interval_seconds':300,
               'push_channel_ids':[chosen['id'],chosen['id'],disabled['id']],
               'plan':{'name':'价格提醒','periods':['5m'],'rules':[{'left':{'name':'PRICE','line':'close'},
                       'op':'gt','right':{'name':'NUMBER','value':10}}]}}
        path='/api/scanner/stock-watches'
        receipt=self.client.post(path,json=watch)
        receipt.raise_for_status()
        self.assertEqual(receipt.json()['start_notice_channels'],1)
        self.assertEqual(self.client.post(path,json=watch).json()['id'],receipt.json()['id'])
        self.assertEqual(len(notify.records()),1)
        self.assertEqual(notify.records()[0]['channel_id'],chosen['id'])
        with patch('app.notifications.send_webhook',side_effect=Rejected('限流')):
            notify.deliver_one()
        notify.init(recover=True)
        self.assertEqual(notify.records()[0]['status'],'retry')
        with self.db() as db:
            db.execute('UPDATE notification_channels SET last_attempt=0')
            db.execute('UPDATE notification_outbox SET next_attempt=0')
        with patch('app.notifications.send_webhook') as send:
            notify.deliver_one()
            _,message,_=send.call_args.args
            self.assertIn('已启动',message['title'])
            self.assertIn('US.QQQ',message['body'])
            self.assertIn('300 秒',message['body'])
        self.assertEqual(notify.records()[0]['status'],'accepted')
        self.assertEqual(self.client.get('/api/scanner/events').json()['items'],[])

    def test_group_creation_receipt_survives_edit_and_cannot_resurrect_a_deletion(self):
        from app.notifications import Notifications
        notify=Notifications(self.db)
        notify.init()
        channel=notify.save({'name':'所选渠道','url':'https://example.test/notify','enabled':True})
        rule={'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}
        plan=self.s.plan({'name':'monitor','periods':['5m'],'rules':[rule],'scope':{'kind':'all','market':'US'}})
        path='/api/scanner/monitors'
        body={'plan_id':plan['id'],'enabled':True,'request_id':'4'*32,'push_channel_ids':[channel['id']]}
        first=self.client.post(path,json=body)
        self.assertEqual(first.status_code,200,first.text)
        ident=first.json()['id']
        self.assertEqual(self.client.post(path,json=body).json()['id'],ident)
        self.assertEqual(first.json()['start_notice_channels'],1)
        self.assertEqual(len(notify.records()),1)
        self.assertEqual(len(self.s.list('monitors')),1)
        self.assertEqual(self.client.post(path,json={**body,'interval_seconds':30}).status_code,409)
        self.assertEqual(self.client.put(path+'/'+ident,json={'request_id':'5'*32}).status_code,422)
        self.client.put(path+'/'+ident,json={'interval_seconds':300}).raise_for_status()
        self.assertEqual(self.client.post(path,json=body).json()['interval_seconds'],300)
        self.client.delete(path+'/'+ident).raise_for_status()
        self.assertEqual(self.client.post(path,json=body).status_code,409)
        self.assertNotEqual(self.client.post(path,json={**body,'request_id':'5'*32}).json()['id'],ident)
        legacy=self.client.post(path,json={'plan_id':plan['id']})
        self.assertEqual(legacy.status_code,200)

    def test_delete_monitor_preserves_history_and_cancels_pending_delivery(self):
        from app.notifications import Notifications
        from unittest.mock import patch
        notifications=Notifications(self.db)
        notifications.init()
        notifications.save({'name':'旧版全部订阅','url':'https://example.test/notify','enabled':True,'all_monitors':True})
        path='/api/scanner/stock-watches'
        rule={'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}
        body={'symbol':'US.AAPL','request_id':'a'*32,'plan':{'rules':[rule],'periods':['5m']}}
        monitor=self.client.post(path,json=body).json()
        ident=monitor['id']
        uri='/api/v1/monitors/'+ident
        row={'symbol':'US.AAPL','period':'5m'}
        point={'time':monitor['activated_at']+60,'close_time':monitor['activated_at']+360,
               'match':True,'valid':True,'confirmed':True}
        self.s.record(monitor,monitor['plan'],row,[point])
        notifications.collect()
        self.assertEqual(notifications.records()[0]['status'],'pending')
        job={'id':'result','monitor_id':ident,'status':'partial','done':3,'total':3,'matched_count':2,
             'finished':100,'created':90,'plan':monitor['plan'],'results':[],'failures':[{}]}
        self.s.put('jobs',job)
        self.s.put('jobs',{**job,'id':'scheduled','status':'paused','created':110,'finished':None})
        state=self.client.get('/api/scanner/monitors/'+ident).json()
        self.assertEqual(state['active_job']['status'],'paused')
        self.assertEqual(state['last_completed_job']['failure_count'],1)
        self.assertEqual(self.client.delete(uri,headers=self.headers(self.read)).status_code,403)
        self.assertEqual(self.client.delete(uri,headers=self.headers(self.admin)).json(),{'id':ident,'deleted':True})
        self.assertEqual(self.client.delete('/api/scanner/monitors/'+ident).status_code,200)
        self.assertEqual(self.client.get('/api/scanner/monitors/'+ident).status_code,404)
        self.assertEqual(self.s.get('jobs','scheduled')['status'],'cancelled')
        self.assertEqual(self.s.get('jobs','result')['status'],'partial')
        self.assertEqual(self.s.get('plans',monitor['plan_id'])['name'],monitor['plan']['name'])
        self.s.record(monitor,monitor['plan'],row,[{**point,'time':point['time']+600}])
        with self.db() as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM scan_events').fetchone()[0],1)
            self.assertEqual(db.execute('SELECT COUNT(*) FROM scan_checkpoints').fetchone()[0],0)
        with patch('app.notifications.send_webhook') as send:
            notifications.collect()
            notifications.deliver_one()
            send.assert_not_called()
        self.assertEqual(notifications.records()[0]['status'],'cancelled')
        self.assertEqual(self.client.post(path,json=body).status_code,409)
        replacement=self.client.post(path,json={**body,'request_id':'b'*32})
        self.assertEqual(replacement.status_code,200)
        self.assertNotEqual(replacement.json()['id'],ident)

    def test_single_stock_watch_is_atomic_and_retryable(self):
        rule = {'left':{'name':'MACD','line':'底部结构'},'op':'eq','right':{'name':'NUMBER','value':1}}
        payload = {'symbol':'US.AAPL','request_id':'1'*32,'plan':{'rules':[rule],'periods':['5m'],'live':False}}
        path = '/api/scanner/stock-watches'
        monitor = self.client.post(path,json=payload)
        monitor.raise_for_status()
        self.assertEqual(monitor.json()['plan']['scope']['symbols'], ['US.AAPL'])
        self.assertEqual(monitor.json()['id'], self.client.post(path,json=payload).json()['id'])
        self.assertEqual(self.client.post(path,json={**payload,'interval_seconds':60}).status_code,409)
        rule['left']['line'] = 'invalid'
        self.assertEqual(self.client.post(path,json={**payload,'request_id':'2'*32}).status_code,422)
        self.assertEqual(len(self.s.list('plans')),1)
        self.assertEqual(len(self.s.list('monitors')),1)

    def test_stock_and_group_session_windows_are_validated_and_persisted(self):
        from test_monitor_sessions import windows
        body={'symbol':'US.AAPL','request_id':'a'*32,'session_windows':windows('US',('20:00','04:00')),
              'schedule':{'kind':'daily','timezone':'America/New_York','times':['22:00']},
              'plan':{'periods':['5m'],'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':1}}]}}
        path='/api/scanner/stock-watches'
        receipt=self.client.post(path,json=body)
        receipt.raise_for_status()
        monitor=receipt.json()
        self.assertEqual(monitor['session_windows'],body['session_windows'])
        self.assertEqual(monitor['schedule']['times'],['22:00'])
        self.assertEqual(self.client.post(path,json=body).json()['id'],monitor['id'])
        self.assertEqual(self.client.post(path,json={**body,'schedule':None}).status_code,409)
        group=self.client.post('/api/scanner/monitors',json={'plan_id':monitor['plan_id'],'session_windows':body['session_windows']}).json()
        edit='/api/scanner/monitors/'+group['id']
        self.assertEqual(self.client.put(edit,json={'session_windows':windows('CN',('19:00','20:10'))}).status_code,422)
        self.assertEqual(self.client.get(edit).json()['session_windows'],body['session_windows'])
        review={'CN':[{'start':'18:10','end':'18:40','basis':'close'}]}
        self.assertEqual(self.client.put(edit,json={'session_windows':review}).json()['session_windows'],review)
        self.assertEqual(self.client.get(edit).json()['session_windows'],review)
        self.assertEqual(self.client.put(edit,json={'session_windows':None}).json()['session_windows'],{})

    def test_push_profiles_and_atomic_task_binding(self):
        from app.notifications import Notifications
        from app.notification_api import install as install_notifications
        from unittest.mock import patch
        notify=Notifications(self.db)
        notify.init()
        a=notify.save({'name':'工作通知','url':'https://work.test/send','enabled':True,'all_monitors':True})
        b=notify.save({'name':'备用通知','url':'https://backup.test/send','headers':{'Authorization':'hidden'}})
        profiles=self.client.get('/api/scanner/push-profiles').json()['items']
        self.assertEqual(profiles,[{k:v for k,v in c.items() if k in ('id','name','enabled')} for c in (a,b)])
        rule={'left':{'name':'MACD','line':'底部结构'},'op':'eq','right':{'name':'NUMBER','value':1}}
        watch={'symbol':'US.AAPL','request_id':'c'*32,'plan':{'rules':[rule],'periods':['5m']},'push_channel_ids':['missing']}
        self.assertEqual(self.client.post('/api/scanner/stock-watches',json=watch).status_code,422)
        self.assertEqual(self.s.list('plans'),[])
        self.assertEqual(self.s.list('monitors'),[])
        watch['push_channel_ids']=[a['id'],b['id']]
        first=self.client.post('/api/scanner/stock-watches',json=watch).json()
        self.assertEqual(first['push_channel_ids'],watch['push_channel_ids'])
        self.assertEqual(first['push_channels'],1)
        self.assertEqual(self.client.post('/api/scanner/stock-watches',json=watch).json()['id'],first['id'])
        self.assertEqual(self.client.post('/api/scanner/stock-watches',json={**watch,'push_channel_ids':[]}).status_code,409)
        path='/api/scanner/monitors/'+first['id']
        self.assertEqual(self.client.put(path,json={'interval_seconds':45}).json()['push_channel_ids'],watch['push_channel_ids'])
        self.assertEqual(self.client.put(path,json={'interval_seconds':50,'push_channel_ids':['missing']}).status_code,422)
        self.assertEqual(self.client.get(path).json()['interval_seconds'],45)
        self.assertEqual(self.client.put(path,json={'push_channel_ids':[]}).json()['push_channels'],0)
        self.assertEqual(self.client.post('/api/scanner/monitors',json={'plan_id':first['plan_id'],'push_channel_ids':['missing']}).status_code,422)
        self.assertEqual(len(self.s.list('monitors')),1)
        group=self.client.post('/api/scanner/monitors',json={'plan_id':first['plan_id'],'push_channel_ids':[a['id']]}).json()
        self.assertEqual(group['push_channel_ids'],[a['id']])
        with self.db() as db:
            for i in range(120):
                ident='legacy-'+str(i)
                db.execute('INSERT INTO scan_monitors VALUES(?,?,0)',(ident,json.dumps({'id':ident,'plan':{'live':True}})))
        install_notifications(self.app,self.db)
        with patch.object(Notifications,'monitors',side_effect=AssertionError('configuration read task list')):
            compact=self.client.get('/api/trade/notifications/profiles').json()
        self.assertEqual(set(compact),{'channels','records'})
        self.assertEqual(len(compact['channels']),2)
        for private in ('monitor_ids','all_monitors','confirmation','https://work.test','hidden'):
            self.assertNotIn(private,json.dumps(compact))
        edited=self.client.put('/api/trade/notifications/channels/'+a['id'],json={'name':'工作通知二','enabled':True})
        self.assertEqual(edited.status_code,200,edited.text)
        self.assertTrue(edited.json()['all_monitors'])
        self.assertEqual(self.client.get('/api/scanner/monitors/legacy-110').json()['push_channel_ids'],[a['id']])

    def test_configured_channel_receives_new_stock_watch_signals(self):
        from app.notifications import Notifications
        from unittest.mock import patch
        notifications=Notifications(self.db)
        notifications.init()
        notifications.save({'name':'监控推送','url':'https://example.test/send','enabled':True,
                            'all_monitors':True,'monitor_ids':[],'confirmation':'confirmed'})
        rule={'left':{'name':'MACD','line':'底部结构'},'op':'eq','right':{'name':'NUMBER','value':1}}
        monitor=self.client.post('/api/scanner/stock-watches',json={'symbol':'US.AAPL','request_id':'3'*32,
            'plan':{'rules':[rule],'periods':['5m'],'live':False}}).json()
        listed=self.client.get('/api/scanner/monitors').json()['items']
        self.assertEqual([(m['id'],m['push_channels']) for m in listed],[(monitor['id'],1)])
        self.assertNotIn('example.test',json.dumps(listed))
        stamp=int(monitor['activated_at'])+1
        point={'time':stamp,'close_time':stamp+300,'match':True,'valid':True,'confirmed':True}
        for _ in range(2):
            self.s.record(monitor,monitor['plan'],{'symbol':'US.AAPL','period':'5m'},[point])
            notifications.collect()
        with patch('app.notifications.send_webhook') as send:
            notifications.deliver_one()
            notifications.deliver_one()
            self.assertEqual(send.call_count,1)
        self.assertEqual([entry['status'] for entry in notifications.records()],['accepted'])

    def test_agent_sector_source_filter_and_cached_metadata(self):
        from unittest.mock import Mock
        rows = [dict(name='半导体 AI', symbol='US.BK8', score=7), dict(name='能源', symbol='US.BK2')]
        page = dict(rows=rows, next_page='third', stale=True, total=80)
        self.s.radar = SimpleNamespace(heatmap=Mock(return_value=page), catalog=Mock(return_value=page))
        headers = self.headers(self.read)
        result = self.client.get('/api/v1/sectors', headers=headers, params={
            'market':'US', 'kind':'theme', 'page':'second', 'q':'ai us.bk8'})
        self.assertEqual(result.json(), {**page, 'rows':[rows[0]]})
        self.s.radar.heatmap.assert_called_once_with('US', 'theme', 'second')
        result = self.client.get('/api/v1/sectors', headers=headers, params={'page':'ignored', 'q':'能源'})
        self.assertEqual(result.json(), {**page, 'rows':[rows[1]]})
        self.s.radar.catalog.assert_called_once_with('CN', 'industry')
        self.assertEqual(self.client.get('/api/v1/sectors', headers=headers).json()['rows'], rows)
        self.assertEqual(len(rows), 2)

    def test_agent_bars_route_preserves_requested_symbol(self):
        from unittest.mock import AsyncMock, Mock
        self.s.load = AsyncMock(return_value=[])
        self.s.market_sources = Mock(side_effect=lambda market:{market:{'history':market}})
        for symbol, market in [('us.Aapl','US'), ('SH.600000','CN'), ('USB','CN')]:
            reply = self.client.get('/api/v1/bars', headers=self.headers(self.read),
                                    params={'symbol':symbol, 'period':'5m'})
            self.assertEqual(reply.json()['source'], market)
            self.s.load.assert_awaited_with(symbol, '5m')

    def test_agent_token_defaults_unicode_limit_and_invalid_scopes(self):
        headers = self.headers(self.admin)
        for body, name in [({}, 'API'), ({'name':'量📊'*55}, '量📊'*50), ({'name':None}, 'None')]:
            result = self.client.post('/api/v1/tokens', headers=headers, json=body).json()
            self.assertEqual(result['scopes'], ['read'])
            with self.db() as db:
                row = db.execute('SELECT name FROM scan_tokens WHERE id=?', (result['id'],)).fetchone()
            self.assertEqual(row[0], name)
        for scopes in (None, []):
            reply = self.client.post('/api/v1/tokens', headers=headers, json={'scopes':scopes})
            self.assertEqual(reply.status_code, 422)

    def test_markets_and_bars_use_per_market_price_and_live_sources(self):
        from unittest.mock import AsyncMock, Mock, patch
        sources = {'US': {'history':'equities', 'live':'stream', 'adjustment':'none', 'calendar':'sessions'},
                   'CN': {'history':'cn_bars', 'live':'cn_bars', 'adjustment':'qfq', 'calendar':'sessions'}}
        rows = [{'provider':'equities','adjustment':'none'}, {'provider':'stream','adjustment':'none'}]
        headers = self.headers(self.read)
        with patch.object(self.s, 'market_sources', side_effect=lambda market=None: sources if not market else {market:sources[market]}), \
             patch.object(self.s, 'load', new=AsyncMock(return_value=rows)):
            markets = self.client.get('/api/v1/markets',headers=headers).json()
            self.assertEqual(markets['adjustment'],'MIXED')
            self.assertEqual(markets['market_sources'],sources)
            bars = self.client.get('/api/v1/bars',params={'symbol':'US.AAPL'},headers=headers).json()
            self.assertEqual(bars['source'],'equities')
            self.assertEqual(bars['bar_providers'],['equities','stream'])
            self.assertEqual(bars['adjustment'],'NONE')
        self.s.radar = SimpleNamespace(members=Mock(side_effect=ValueError('boards 不提供板块成分')))
        response = self.client.get('/api/v1/sectors/members',params={'symbol':'SH.BK001'},headers=headers)
        self.assertEqual(response.status_code,422)
        self.assertIn('boards',response.json()['detail'])
    def test_limit_board_read_contract_matches_browser(self):
        from datetime import date, timedelta
        from unittest.mock import patch
        from app.radar import Radar
        import io

        self.s.radar=Radar(None,self.db)
        day=(date.today()-timedelta(days=1)).isoformat()
        def fixture(request, timeout):
            sealed='getTopicZTPool' in request.full_url
            item={'m':1,'c':'600001' if sealed else '600002','n':'样本','p':12345,'amount':200,
                  'ltsz':400,'hs':3.2,'fund':10 if sealed else None}
            return io.BytesIO(json.dumps({'rc':0,'data':{'qdate':day.replace('-',''),'tc':1,'pool':[item]}}).encode())
        path='/api/v1/limit-up'
        self.assertEqual(self.client.get(path).status_code,401)
        with patch.object(self.s.calendar,'days',return_value=[day]), patch('app.market_analytics.urllib.request.urlopen',side_effect=fixture):
            data=self.client.get(path,headers=self.headers(self.read)).json()
            self.assertEqual(data,self.client.get('/api/radar/limit-up',params={'day':day}).json())
            self.assertEqual(data['sealed'][0]['seal_to_turnover_pct'],5)
            self.assertEqual(data['sealed'][0]['seal_to_float_pct'],2.5)
            self.assertIsNone(data['broken'][0]['seal_to_turnover_pct'])
            self.assertEqual(self.client.get(path,params={'day':'2100-01-01'},headers=self.headers(self.read)).status_code,422)
        self.assertIn('LimitBoardStock',self.app.openapi()['components']['schemas'])
    def test_slow_job_history_keeps_other_requests_responsive(self):
        import threading
        from concurrent.futures import ThreadPoolExecutor
        from unittest.mock import patch

        started = threading.Event()
        released = threading.Event()
        responsive = []

        def slow_history(*args):
            started.set()
            responsive.append(released.wait(3))
            return []

        @self.app.get('/test-shared-setting')
        async def shared_setting():
            released.set()
            return {'value': 'light'}

        with patch.object(self.s, 'job_summaries', side_effect=slow_history):
            with TestClient(self.app) as client, ThreadPoolExecutor(max_workers=1) as worker:
                pending = worker.submit(client.get, '/api/scanner/jobs?limit=50')
                try:
                    self.assertTrue(started.wait(3))
                    self.assertEqual(client.get('/test-shared-setting').json(), {'value': 'light'})
                    self.assertEqual(pending.result(timeout=3).status_code, 200)
                finally:
                    released.set()
        self.assertEqual(responsive, [True], 'Job history blocked the event loop')

    def test_job_history_uses_index_and_preserves_legacy_order(self):
        for ident, created in [('older', 100), ('newer', 200), ('tied', 200)]:
            self.s.put('jobs', {'id': ident, 'status': 'completed', 'created': created})
        self.s.put('jobs', {'id': 'legacy', 'status': 'completed'})
        statements = []
        original_db = self.s.db

        @contextmanager
        def traced_db():
            with original_db() as db:
                db.set_trace_callback(statements.append)
                yield db

        self.s.db = traced_db
        try:
            items = self.s.job_summaries(limit=2)
        finally:
            self.s.db = original_db
        self.assertEqual([item['id'] for item in items], ['legacy', 'tied'])
        query = next(statement for statement in statements if statement.startswith('SELECT payload FROM scan_job_history'))
        with self.db() as db:
            plan = [row[3] for row in db.execute('EXPLAIN QUERY PLAN ' + query)]
        self.assertFalse(any('USE TEMP B-TREE' in detail for detail in plan), plan)
        following = self.s.job_summaries(cursor='200:tied')
        self.assertEqual([item['id'] for item in following], ['newer', 'older'])

    def test_read_only_request_lookup_recovers_an_unconfirmed_receipt(self):
        from unittest.mock import AsyncMock, patch
        h=self.headers(self.admin)
        saved=self.client.post('/api/v1/plans',headers=h,json={'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}]}).json()
        with patch.object(self.s,'execute',new=AsyncMock()):
            submitted=self.client.post('/api/v1/plans/'+saved['id']+'/run',headers=h,json={'request_id':'lookup-intent'}).json()
            recovered=self.client.get('/api/v1/requests/lookup-intent',headers=self.headers(self.read))
            self.assertEqual(recovered.status_code,200,recovered.text)
            self.assertEqual(recovered.json()['job_id'],submitted['id'])
            self.assertEqual(len(self.s.list('jobs')),1)
            self.assertEqual(self.client.get('/api/v1/requests/not-submitted',headers=h).status_code,404)
            self.assertEqual(len(self.s.list('jobs')),1)

    def test_auth_scopes_revoke(self):
        self.assertEqual(self.client.get('/api/v1/watchlists').status_code,401)
        self.assertEqual(self.client.get('/api/v1/watchlists',headers=self.headers(self.read)).status_code,200)
        self.assertEqual(self.client.post('/api/v1/tokens',headers=self.headers(self.read),json={}).status_code,403)
        self.assertEqual(self.client.delete('/api/v1/tokens/'+self.read['id'],headers=self.headers(self.admin)).status_code,200)
        self.assertEqual(self.client.get('/api/v1/watchlists',headers=self.headers(self.read)).status_code,401)
    def test_named_transition_rule_persists_and_copies(self):
        h=self.headers(self.admin)
        for op in ['cross_below','fall','enter_eq','rise_eq','fall_eq']:
            p={'name':'命名条件验收','rules':[{'name':'从上方降到三','left':{'name':'SIXPULSE','line':'GREENS'},'op':op,'right':{'name':'NUMBER','value':3}}]}
            saved=self.client.post('/api/v1/plans',headers=h,json=p)
            self.assertEqual(saved.status_code,200,saved.text)
            ident=saved.json()['id']
            self.assertEqual(self.client.get('/api/v1/plans/'+ident,headers=h).json()['rules'][0]['name'],'从上方降到三')
            copied=self.client.post('/api/v1/plans/'+ident+'/copy',headers=h).json()
            self.assertEqual(copied['rules'][0]['op'],op)
            self.assertEqual(copied['rules'][0]['name'],'从上方降到三')

    def test_crud_and_version_pinning(self):
        h=self.headers(self.admin);p={'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}]}
        r=self.client.post('/api/v1/plans',headers=h,json=p);self.assertEqual(r.status_code,200,r.text);ident=r.json()['id']
        m=self.client.post('/api/v1/monitors',headers=h,json={'plan_id':ident,'enabled':False});self.assertEqual(m.status_code,200,m.text)
        self.assertEqual(self.client.put('/api/v1/plans/'+ident,headers=h,json=p).json()['version'],2)
        self.assertEqual(self.s.get('monitors',m.json()['id'])['plan_version'],1)
    def test_monitor_action_contract_across_browser_and_agent(self):
        h = self.headers(self.admin)
        p = {'rules':[{'left':{'name':'PRICE','line':'close'}, 'op':'gt',
                       'right':{'name':'NUMBER','value':10}}]}
        plan = self.client.post('/api/v1/plans', headers=h, json=p).json()
        monitor = self.client.post('/api/v1/monitors', headers=h,
                                   json={'plan_id':plan['id'], 'enabled':False}).json()
        path = '/monitors/' + monitor['id']
        self.assertTrue(self.client.post('/api/scanner' + path + '/start').json()['enabled'])
        invalid = self.client.post('/api/v1' + path + '/restart', headers=h)
        self.assertEqual((invalid.status_code, invalid.json()['detail']), (422, '操作须为 start 或 pause'))
        self.assertTrue(self.s.get('monitors', monitor['id'])['enabled'])
        self.assertFalse(self.client.post('/api/v1' + path + '/pause', headers=h).json()['enabled'])
        self.assertEqual(self.client.post('/api/scanner/monitors/missing/pause').status_code, 404)

    def test_history_fields_roundtrip_and_monitor_policy(self):
        h=self.headers(self.admin)
        p={'rules':[{'left':{'name':'PRICE','line':'close','offset':1},'op':'gt','right':{'name':'NUMBER','value':10},'offset':2,'temporal':'streak','window':5,'min_count':2,'max_count':3}]}
        r=self.client.post('/api/v1/plans',headers=h,json=p);self.assertEqual(r.status_code,200,r.text)
        saved=r.json();rule=saved['rules'][0]
        self.assertEqual((rule['offset'],rule['left']['offset'],rule['min_count'],rule['max_count']),(2,1,2,3))
        m=self.client.post('/api/v1/monitors',headers=h,json={'plan_id':saved['id'],'enabled':False,'event_mode':'each_bar'})
        self.assertEqual(m.json()['event_mode'],'each_bar')
        self.assertEqual(self.client.post('/api/v1/monitors',headers=h,json={'plan_id':saved['id'],'event_mode':'invalid'}).status_code,422)

    def test_scope_dedup(self):
        import asyncio
        rows=asyncio.run(self.s.resolve({'kind':'all'}))
        self.assertEqual(len(rows),2);self.assertEqual(rows[0]['groups'],['甲','乙'])

    def seed_markets(self):
        ws={'markets':{'US':{'groups':[{'id':'us','name':'美股组','symbols':['US.AAPL','SH.600519']},{'id':'radar-favorites','name':'关注板块','symbols':['US.LIST20077']}]},'CN':{'groups':[{'id':'cn','name':'A股组','symbols':['SH.600519','SZ.000001']},{'id':'radar-favorites','name':'关注板块','symbols':['SH.LIST0002']}]}}}
        with self.db() as db:db.execute("UPDATE settings SET value=? WHERE key='workspace'",(json.dumps(ws),))

    def test_market_scope_is_enforced_on_backend_and_legacy_preserved(self):
        import asyncio
        self.seed_markets()
        us=asyncio.run(self.s.resolve({'kind':'all','market':'US'}))
        cn=asyncio.run(self.s.resolve({'kind':'all','market':'CN'}))
        self.assertEqual({r['symbol'] for r in us},{'US.AAPL','US.LIST20077'})
        self.assertEqual({r['symbol'] for r in cn},{'SH.600519','SZ.000001','SH.LIST0002'})
        self.assertEqual(len(asyncio.run(self.s.resolve({'kind':'all'}))),5)
        self.assertEqual([r['symbol'] for r in asyncio.run(self.s.resolve({'kind':'favorites','market':'US'}))],['US.LIST20077'])
        with self.assertRaisesRegex(ValueError,'当前市场'):
            asyncio.run(self.s.resolve({'kind':'symbols','market':'CN','symbols':['US.AAPL']}))
        with self.assertRaisesRegex(ValueError,'为空'):
            asyncio.run(self.s.resolve({'kind':'groups','market':'CN','groups':['US:us']}))

    def test_market_preview_watchlists_and_job_metadata(self):
        self.seed_markets();h=self.headers(self.admin)
        w=self.client.get('/api/v1/watchlists?market=CN',headers=h)
        self.assertEqual({g['market'] for g in w.json()['groups']},{'CN'})
        preview=self.client.post('/api/v1/scope-preview',headers=h,json={'kind':'groups','market':'CN','groups':['CN:cn']})
        self.assertEqual(preview.status_code,200,preview.text)
        self.assertEqual(preview.json()['total'],2)
        self.assertEqual({r['symbol'] for r in preview.json()['rows']},{'SH.600519','SZ.000001'})
        self.assertEqual(self.client.post('/api/v1/scope-preview',headers=h,json={'kind':'all','market':'HK'}).status_code,422)
        self.s.put('jobs',{'id':'job','status':'running','plan':{'scope':{'kind':'all','market':'US'}}})
        self.assertEqual(self.client.get('/api/v1/jobs',headers=h).json()['items'][0]['market'],'US')

    def test_market_member_expansion_dedup_and_cross_market_rejection(self):
        import asyncio
        from unittest.mock import Mock
        self.seed_markets()
        self.s.radar=SimpleNamespace(members=Mock(return_value={'rows':[{'symbol':'SH.600519','name':'茅台'},{'symbol':'SH.600519','name':'茅台'}]}))
        rows=asyncio.run(self.s.resolve({'kind':'members','market':'CN','symbols':['SH.LIST0002','SH.LIST0003']}))
        self.assertEqual(len(rows),1);self.assertEqual(rows[0]['groups'],['SH.LIST0002','SH.LIST0003'])
        self.s.radar.members.reset_mock()
        with self.assertRaisesRegex(ValueError,'当前市场'):
            asyncio.run(self.s.resolve({'kind':'members','market':'CN','symbols':['US.LIST20077']}))
        self.s.radar.members.assert_not_called()

    def test_async_job_api_controls_idempotency_and_ready_state(self):
        from unittest.mock import AsyncMock, patch
        h=self.headers(self.admin)
        body={'scope':{'kind':'symbols','market':'US','symbols':['US.AAPL']},
              'rules':[{'left':{'name':'PRICE','line':'close'},'op':'gt','right':{'name':'NUMBER','value':10}}]}
        saved=self.client.post('/api/v1/plans',headers=h,json=body).json()
        self.assertTrue(saved['live'])
        endpoint='/api/v1/plans/'+saved['id']+'/run'
        with patch.object(self.s,'execute',new=AsyncMock()):
            started=self.client.post(endpoint,headers={**h,'Idempotency-Key':'intent-1'})
            self.assertEqual(started.status_code,202,started.text)
            job=started.json()
            repeated=self.client.post(endpoint,headers=h,json={'request_id':'intent-1'}).json()
            self.assertEqual(job['id'],repeated['id'])
            self.assertTrue(repeated['reused'])
            progress=self.client.get('/api/v1/jobs/'+job['id']+'?summary=true',headers=h).json()
            self.assertNotIn('results',progress)
            pending=self.client.get('/api/v1/plans/'+saved['id']+'/results',headers=h).json()
            self.assertFalse(pending['ready'])
            self.assertEqual(pending['job_id'],job['id'])
            root='/api/v1/jobs/'+job['id']
            self.assertEqual(self.client.post(root+'/pause',headers=h).json()['status'],'paused')
            self.assertEqual(self.client.post(root+'/resume',headers=h).json()['status'],'queued')
            self.assertEqual(self.client.post(root+'/cancel',headers=h).json()['status'],'cancelled')
            self.assertEqual(self.client.get('/api/v1/jobs?market=US&limit=10',headers=h).json()['items'][0]['id'],job['id'])
        schedule={'kind':'daily','times':['15:10'],'timezone':'Asia/Shanghai','weekdays':[0,1,2,3,4]}
        monitor=self.client.post('/api/v1/monitors',headers=h,json={'plan_id':saved['id'],'enabled':False,'schedule':schedule})
        self.assertEqual(monitor.status_code,200,monitor.text)
        self.assertEqual(monitor.json()['schedule'],schedule)
        ident=monitor.json()['id']
        changed=self.client.put('/api/v1/monitors/'+ident,headers=h,json={'interval_seconds':1800,'schedule':None})
        self.assertEqual(changed.status_code,200,changed.text)
        self.assertFalse(changed.json()['enabled'])
        self.assertEqual(changed.json()['interval_seconds'],1800)
        self.assertIsNone(changed.json()['schedule'])
        self.assertEqual(len(self.s.list('monitors')),1)

        bad=self.client.post('/api/v1/monitors',headers=h,json={'plan_id':saved['id'],'enabled':False,'schedule':{'kind':'daily','times':['26:00']}})
        self.assertEqual(bad.status_code,422,bad.text)

    def test_scope_preview_uses_cached_names_without_waiting_for_opend(self):
        from unittest.mock import Mock
        self.s.main.bridge=type('Bridge',(),{'names':Mock(side_effect=AssertionError('network lookup'))})()
        result=self.client.post('/api/scanner/scope-preview',json={'kind':'all','market':'US'})
        self.assertEqual(result.status_code,200,result.text)
        self.s.main.bridge.names.assert_not_called()

    def test_job_history_pagination_keeps_equal_time_records(self):
        h=self.headers(self.admin)
        for index in range(3):
            self.s.put('jobs',{'id':str(index).zfill(32),'status':'completed','created':2000,
                'finished':2001,'done':1,'total':1,'results':[],'plan':{'name':'history','scope':{'market':'CN'}}})
        first=self.client.get('/api/v1/jobs?limit=2',headers=h).json()
        self.assertTrue(first['has_more'])
        following=self.client.get('/api/v1/jobs',headers=h,params={'limit':2,'cursor':first['next_cursor']}).json()
        ids=[item['id'] for item in first['items']+following['items']]
        self.assertEqual(len(set(ids)),3)
        self.assertFalse(following['has_more'])

    def test_health_tracks_finish_time_after_resuming_an_older_job(self):
        for ident,created,finished in [('old',2000,5000),('new',3000,4000)]:
            self.s.put('jobs',{'id':ident,'status':'completed','created':created,'finished':finished})
        result=self.client.get('/api/v1/health',headers=self.headers(self.read)).json()
        self.assertEqual(result['last_successful_scan'],5000)

    def test_sector_name_from_source_catalog(self):
        with self.db() as db:
            db.execute('CREATE TABLE radar_cache(key TEXT,payload TEXT)')
            db.execute('INSERT INTO radar_cache VALUES(?,?)',('catalog:US:concept',json.dumps({'rows':[{'symbol':'US.LIST20077','name':'半导体精选'}]})))
        self.assertEqual(self.s.watchlists()['names']['US.LIST20077'],'半导体精选')

if __name__=='__main__':unittest.main()
