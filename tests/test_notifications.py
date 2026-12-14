import asyncio
import io
import os
import json
import sqlite3
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch


class NotificationTests(unittest.TestCase):
    def test_mail_transport(self):
        import ssl
        smtp = dict(host='smtp.example.com', sender='from@example.com',
                    recipient='to@example.com', password='fixture-only')
        for port, transport in [('465', 'SMTP_SSL'), ('587', 'SMTP')]:
            channel = self.service.save(dict(name='mail'+port, format='email',
                                             smtp=dict(smtp, port=port)))
            self.assertNotIn('smtp', channel)
            for field in ('host', 'sender', 'recipient', 'password'):
                self.assertNotIn(smtp[field], str(self.service.profiles()))
            self.service.save(dict(name='edited', format='email', smtp={}), channel['id'])
            with self.assertRaises(ValueError):
                self.service.save(dict(name='retarget', format='email',
                                       smtp={'host':'other.example.com'}), channel['id'])
            self.service.test(channel['id'])
            with patch('smtplib.'+transport) as connect, patch('app.notifications.send_webhook') as hook:
                self.service.deliver_one()
                client = connect.return_value
                hook.assert_not_called()
                if port == '587':
                    self.assertEqual(client.method_calls[0][0], 'starttls')
                    context = client.starttls.call_args.kwargs['context']
                else:
                    context = connect.call_args.kwargs['context']
                self.assertEqual(context.verify_mode, ssl.CERT_REQUIRED)
                self.assertTrue(context.check_hostname)
                client.login.assert_called_once_with(smtp['sender'], smtp['password'])
                mail = client.send_message.call_args.args[0]
                self.assertEqual(mail['To'], smtp['recipient'])
                self.assertIn('通知测试', mail['Subject'])
                self.assertEqual(self.service.records()[0]['status'], 'accepted')

    def test_mail_rejects_invalid_inputs(self):
        for change in ({'port':'25'}, {'recipient':'test@example.com\r\nBcc: leak@example.com'},
                       {'host':'http://example.org'}, {'password':''}):
            smtp = dict(host='smtp.example.com', port='465', sender='from@example.com',
                        recipient='to@example.com', password='fixture-only')
            with self.assertRaises(ValueError):
                self.service.save(dict(name='mail', format='email', smtp={**smtp, **change}))

    def test_delayed_signal_identifies_historical_notification(self):
        from app.notifications import format_event
        event={'symbol':'SZ.159869','confirmation':'confirmed','delivery_kind':'delayed'}
        self.assertIn('历史补发',format_event(event)['title'])
        self.assertNotIn('历史补发',format_event({**event,'delivery_kind':'realtime'})['title'])

    def setUp(self):
        from app.notifications import Notifications
        # These tests intercept the platform proxy opener. Always select that transport.
        self.enterContext(patch.dict(os.environ,{'https_proxy':'http://127.0.0.1:1','no_proxy':'127.0.0.1,localhost','NO_PROXY':'127.0.0.1,localhost'}))
        self.tmp = tempfile.TemporaryDirectory()
        self.path = Path(self.tmp.name) / 'db'
        with self.db() as db:
            db.executescript('CREATE TABLE scan_events(cursor INTEGER PRIMARY KEY AUTOINCREMENT,event_id TEXT UNIQUE,monitor_id TEXT,payload TEXT); CREATE TABLE scan_monitors(id TEXT PRIMARY KEY,payload TEXT);')
            db.execute('INSERT INTO scan_monitors VALUES(?,?)', ('m1', json.dumps({'id':'m1','name':'日线监控','enabled':True})))
        self.service = Notifications(self.db, self.path)
        self.service.init()

    @contextmanager
    def db(self):
        db = sqlite3.connect(self.path, timeout=5)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()

    def tearDown(self):
        self.tmp.cleanup()

    def test_start_notice_uses_beijing_for_market_hours_fixed_weekdays_and_expiry(self):
        from datetime import datetime
        from zoneinfo import ZoneInfo
        from app.notifications import start_message
        bj=ZoneInfo('Asia/Shanghai')
        def stamp(date): return datetime.fromisoformat(date).replace(tzinfo=bj).timestamp()
        monitor={'name':'QQQ','plan':{'periods':['60m'],'scope':{'market':'US'}},'interval_seconds':300,
                 'schedule':{'times':['16:00'],'weekdays':[4],'timezone':'America/New_York'},
                 'validity':{'mode':'until','expires_at':stamp('2026-12-10T18:00')}}
        for day,window,slot in [('2026-07-15','21:30–次日 04:00','周六 04:00'),
                                ('2026-12-03','22:30–次日 05:00','周六 05:00')]:
            text=start_message({**monitor,'activated_at':stamp(day)})['body']
            for expected in (window,slot,'2026-12-10 18:00（北京时间）'):
                self.assertIn(expected,text)
        monitor.update(session_windows={'US':[{'start':'23:00','end':'01:30','timezone':'Asia/Shanghai'}]},
                       validity={'mode':'once'},schedule=None)
        self.assertIn('23:00–次日 01:30',start_message(monitor)['body'])
        self.assertIn('一次性',start_message(monitor)['body'])

    def channel(self, **changes):
        return self.service.save({'name':'我的微信','url':'https://notify.example.test/send', 'headers':{'Authorization':'Bearer test-token'},
            'format':'form','title_field':'title','body_field':'desp','success_field':'code','success_value':'0',
            'enabled':True,'monitor_ids':['m1'],'confirmation':'confirmed','daily_limit':5, **changes})

    def event(self, ident='e1', confirmation='confirmed', monitor='m1'):
        event = {'event_id':ident,'monitor_id':monitor,'symbol':'US.AAPL','name':'苹果',
                 'period':'1d','time':1700000000,'confirmation':confirmation,'detected_at':1700000001}
        with self.db() as db:
            db.execute('INSERT INTO scan_events(event_id,monitor_id,payload) VALUES(?,?,?)', (ident,monitor,json.dumps(event)))

    def test_queued_alert_uses_current_external_gateway(self):
        import os
        self.channel()
        self.event()
        self.service.collect()
        with self.db() as db:
            db.execute('UPDATE notification_outbox SET message=?',(json.dumps({'title':'old','body':'https://192.168.1.5:8443/chart'}),))
        with patch.dict(os.environ, {'PUBLIC_TRADING_URL':'https://market.example.test:10443'}), patch('app.notifications.send_webhook') as send:
            self.service.deliver_one()
        body = send.call_args.args[1]['body']
        self.assertIn('https://market.example.test:10443/chart?symbol=US.AAPL&period=1d',body)
        self.assertNotIn('192.168',body)

    def test_worker_retries_collection_and_stops_on_cancellation(self):
        timeline = []

        def collect():
            timeline.append('collect')
            if len(timeline) == 1:
                raise sqlite3.OperationalError('busy')

        async def delay(seconds):
            timeline.append(seconds)
            if timeline.count(2) == 2:
                raise asyncio.CancelledError

        with patch.object(self.service, 'init') as init, \
                patch.object(self.service, 'collect', side_effect=collect), \
                patch.object(self.service, 'deliver_one', side_effect=lambda: timeline.append('send')), \
                patch('app.notifications.asyncio.sleep', side_effect=delay), \
                patch('app.notifications.logging.error') as log:
            with self.assertRaises(asyncio.CancelledError):
                asyncio.run(self.service.run())
        init.assert_called_once_with(True)
        log.assert_called_once()
        self.assertEqual(timeline, ['collect', 2, 'collect', 'send', 2])

    def test_future_events_only_and_restart_deduplicates(self):
        self.event('old')
        channel = self.channel()
        self.event('preview', 'preview')
        self.event('other', monitor='another')
        self.event()
        self.service.collect()
        self.service.init()
        self.service.collect()
        records = self.service.records()
        self.assertEqual([(x['event_id'],x['channel_id']) for x in records], [('e1',channel['id'])])
        self.assertNotIn('notify.example.test', json.dumps(self.service.channels()))
        self.assertNotIn('test-token', json.dumps(self.service.channels()))

    def test_api_rejection_retry_and_acknowledgement_are_persisted(self):
        channel = self.channel()
        self.event()
        self.service.collect()
        with patch('urllib.request.OpenerDirector.open', return_value=io.BytesIO(b'{"code":40001}')):
            self.service.deliver_one()
        record = self.service.records()[0]
        self.assertEqual(record['status'], 'retry')
        self.assertEqual(record['attempts'], 1)
        with self.db() as db:
            db.execute('UPDATE notification_outbox SET next_attempt=0')
            db.execute('UPDATE notification_channels SET last_attempt=0')
        self.service.init()
        with patch('urllib.request.OpenerDirector.open', return_value=io.BytesIO(b'{"code":0,"data":{"pushid":"p1"}}')) as send:
            self.service.deliver_one()
        self.assertEqual(self.service.records()[0]['status'], 'accepted')
        self.assertEqual(self.service.records()[0]['attempts'], 2)
        self.assertEqual(send.call_args.args[0].method, 'POST')
        self.assertEqual(send.call_args.args[0].full_url, 'https://notify.example.test/send')
        self.assertEqual(send.call_args.args[0].get_header('Authorization'), 'Bearer test-token')
        self.assertIn('desp=', send.call_args.args[0].data.decode())
        self.service.deliver_one()
        self.assertEqual(self.service.records()[0]['attempts'], 2)

    def test_unknown_transport_outcome_is_not_blindly_retried_or_leaked(self):
        self.channel()
        self.event()
        self.service.collect()
        with patch('urllib.request.OpenerDirector.open', side_effect=TimeoutError('https://notify.example.test/send')):
            self.service.deliver_one()
        record = self.service.records()[0]
        self.assertEqual(record['status'], 'unknown')
        self.assertNotIn('notify.example.test', json.dumps(record))

    def test_adding_stock_watches_keeps_queued_and_uncollected_signals_for_existing_monitor(self):
        channel=self.channel()
        self.event('queued')
        self.service.collect()
        self.event('awaiting_collection')
        self.event('before_subscription',monitor='new_stock_watch')
        self.service.save({**channel,'all_monitors':True},channel['id'])
        self.event('after_subscription',monitor='new_stock_watch')
        self.service.collect()
        self.assertEqual({row['event_id']:row['status'] for row in self.service.records()},
                         {key:'pending' for key in ['queued','awaiting_collection','after_subscription']})

    def test_profile_only_update_keeps_routes_and_delete_cancels_queue(self):
        channel = self.channel()
        ident = channel['id']
        self.assertEqual(self.service.profile_choices(), [
            {'id':ident, 'name':channel['name'], 'enabled':True}])
        profile, = self.service.profiles()
        self.assertTrue({'monitor_ids','all_monitors','confirmation','url','headers',
                         'routing_revision'}.isdisjoint(profile))
        updated = self.service.save({**profile,'name':'新名称'}, ident)
        self.assertEqual(updated['monitor_ids'], ['m1'])
        self.assertTrue(updated['has_headers'])
        self.service.test(ident)
        self.service.delete(ident)
        self.assertEqual(self.service.records()[0]['status'], 'cancelled')
        self.assertEqual(self.service.channels(), [])
        with self.assertRaises(KeyError):
            self.service.delete(ident)

    def test_disable_cancels_pending_and_keeps_secret_when_omitted(self):
        c = self.channel()
        self.event()
        self.service.collect()
        c = self.service.save({**c, 'enabled':False}, c['id'])
        self.assertTrue(c['has_url'])
        self.assertEqual(self.service.records()[0]['status'], 'cancelled')

    def test_daily_limit_and_test_share_persistent_budget(self):
        c = self.channel(daily_limit=1)
        self.service.test(c['id'])
        self.event()
        self.service.collect()
        with patch('urllib.request.OpenerDirector.open', return_value=io.BytesIO(b'{"code":0}')):
            self.service.deliver_one()
            with self.db() as db:
                db.execute('UPDATE notification_channels SET last_attempt=0')
            self.service.deliver_one()
        self.assertEqual([r['status'] for r in self.service.records()].count('accepted'), 1)
        self.assertEqual([r['status'] for r in self.service.records()].count('pending'), 1)

    def test_full_budget_backlog_does_not_block_another_channel(self):
        from datetime import datetime
        from zoneinfo import ZoneInfo
        first = self.channel(daily_limit=1)
        for index in range(101):
            self.event('backlog-' + str(index))
        self.service.collect()
        day = datetime.now(ZoneInfo('Asia/Shanghai')).date().isoformat()
        with self.db() as db:
            db.execute('UPDATE notification_channels SET budget_day=?,budget_used=1 WHERE id=?', (day, first['id']))
        second = self.channel(name='second')
        self.event('new')
        self.service.collect()
        with patch('urllib.request.OpenerDirector.open', return_value=io.BytesIO(b'{"code":0}')):
            self.service.deliver_one()
        self.assertEqual(next(r for r in self.service.records() if r['channel_id']==second['id'])['status'], 'accepted')

    def test_monitor_routing_cutover_pending_cancellation_and_retries(self):
        from app.notifications import set_monitor_routes, Rejected
        one=self.channel()
        two=self.channel(name='archive',monitor_ids=[])
        def choose(ids):
            with self.db() as db:
                db.execute('BEGIN IMMEDIATE')
                set_monitor_routes(db,'m1',ids)
        self.event('old-close')
        self.event('old-live','preview')
        choose([one['id'],two['id']])
        self.event('new-live','preview')
        self.service.collect()
        got={(r['channel_id'],r['event_id']) for r in self.service.records()}
        self.assertEqual(got,{(one['id'],'old-close'),(one['id'],'new-live'),(two['id'],'new-live')})
        choose([two['id']])
        self.assertTrue(all(r['status']=='cancelled' for r in self.service.records() if r['channel_id']==one['id']))
        def change_during_send(*args):
            choose([])
            choose([two['id']])
            raise Rejected('rejected')
        with patch('app.notifications.send_webhook',side_effect=change_during_send):
            self.service.deliver_one()
        self.assertTrue(all(r['status']=='cancelled' for r in self.service.records()))
        self.event('next','preview')
        self.service.collect()
        with patch('app.notifications.send_webhook',side_effect=Rejected('retry')):
            with self.db() as db:db.execute('UPDATE notification_channels SET last_attempt=0')
            self.service.deliver_one()
        self.service.init(recover=True)
        self.assertEqual(self.service.records()[0]['status'],'retry')
        self.assertEqual(self.service.records()[0]['event_id'],'next')
        choose([])
        self.event('silent')
        self.service.collect()
        self.assertTrue(all(r['status']=='cancelled' for r in self.service.records()))

    def test_subscription_edits_during_delivery_do_not_retry_the_old_signal(self):
        from app.notifications import Rejected
        channel = self.channel()
        self.event()
        self.service.collect()
        def edit_and_reject(*args):
            self.service.save({**channel, 'monitor_ids': []}, channel['id'])
            self.service.save(channel, channel['id'])
            raise Rejected('test rejection')
        with patch('app.notifications.send_webhook', side_effect=edit_and_reject) as send:
            self.service.deliver_one()
            self.assertEqual(self.service.records()[0]['status'], 'cancelled')
            self.service.deliver_one()
            self.assertEqual(send.call_count, 1)

    def test_recovery_cancels_legacy_retry_outside_current_subscription(self):
        channel = self.channel()
        self.event()
        self.service.collect()
        self.service.save({**channel, 'monitor_ids': []}, channel['id'])
        with self.db() as db:
            db.execute("UPDATE notification_outbox SET status='retry'")
        self.service.init(recover=True)
        self.assertEqual(self.service.records()[0]['status'], 'cancelled')

    def test_invalid_channel_or_monitor_rejected(self):
        for change in [{'format':'unknown'}, {'url':'file:///etc/passwd'}, {'monitor_ids':['missing']}]:
            with self.assertRaises(ValueError):
                self.channel(**change)

    def test_custom_json_request_works_against_a_local_http_receiver(self):
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
        import threading
        received=[]
        class Receiver(BaseHTTPRequestHandler):
            def do_POST(self):
                received.append((self.path,self.headers.get('Authorization'),json.loads(self.rfile.read(int(self.headers['Content-Length'])))))
                self.send_response(200);self.end_headers();self.wfile.write(b'{"result":{"ok":true}}')
            def log_message(self,*args):
                pass
        server=ThreadingHTTPServer(('127.0.0.1',0),Receiver)
        thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
        try:
            self.channel(url=f'http://127.0.0.1:{server.server_port}/hook',format='json',title_field='subject',body_field='content',extra_fields={'room':'alerts'},success_field='result.ok',success_value='true')
            self.event();self.service.collect();self.service.deliver_one()
            self.assertEqual(self.service.records()[0]['status'],'accepted')
            self.assertEqual(received[0][0:2],('/hook','Bearer test-token'))
            self.assertEqual(received[0][2]['room'],'alerts')
            self.assertIn('subject',received[0][2]);self.assertIn('content',received[0][2])
        finally:
            server.shutdown();server.server_close();thread.join()

    def test_changed_url_needs_explicit_headers_and_http_success_can_have_empty_body(self):
        c=self.channel()
        with self.assertRaises(ValueError):
            self.service.save({**c,'url':'https://another.example.test/hook'},c['id'])
        c=self.service.save({**c,'url':'https://another.example.test/hook','headers':{},'success_field':''},c['id'])
        self.assertFalse(c['has_headers'])
        self.event();self.service.collect()
        with patch('urllib.request.OpenerDirector.open',return_value=io.BytesIO(b'')):
            self.service.deliver_one()
        self.assertEqual(self.service.records()[0]['status'],'accepted')

    def test_json_configuration_api_keeps_url_and_headers_private(self):
        from fastapi import FastAPI
        from fastapi.testclient import TestClient
        from app.notification_api import install
        app=FastAPI();install(app,self.db)
        with TestClient(app) as client:
            response=client.post('/api/trade/notifications/channels',json={'name':'Webhook','url':'https://example.test/private-key','headers':{'Authorization':'Bearer private-token'},'monitor_ids':['m1']})
            self.assertEqual(response.status_code,200,response.text)
            self.assertNotIn('private-key',response.text);self.assertNotIn('private-token',response.text)
            config=client.get('/api/trade/notifications').json()
            self.assertTrue(config['channels'][0]['has_url'])
            self.assertTrue(config['channels'][0]['has_headers'])
            self.assertNotIn('private-token',json.dumps(config))

    def test_interrupted_request_is_unknown_and_api_read_does_not_reset_active_send(self):
        self.channel()
        self.event()
        self.service.collect()
        with self.db() as db:
            db.execute("UPDATE notification_outbox SET status='sending'")
        self.service.init()
        self.assertEqual(self.service.records()[0]['status'], 'sending')
        self.service.init(recover=True)
        self.assertEqual(self.service.records()[0]['status'], 'unknown')

    def test_configuration_reads_and_test_do_not_fetch_market_data(self):
        from fastapi import FastAPI
        from fastapi.testclient import TestClient
        from app.notification_api import install
        app = FastAPI()
        install(app, self.db)
        with TestClient(app) as client:
            c = self.channel()
            response = client.get('/api/trade/notifications')
            self.assertEqual(response.status_code, 200)
            self.assertNotIn('notify.example.test', response.text)
            self.assertNotIn('test-token', response.text)
            response = client.post('/api/trade/notifications/channels/'+c['id']+'/test')
            self.assertEqual(response.status_code, 200)
            self.assertEqual(response.json()['status'], 'pending')
            self.assertEqual(client.post('/api/trade/notifications/channels/'+c['id']+'/test').status_code, 422)

    def test_scanner_produced_event_enters_outbox_without_another_market_request(self):
        from app.scan_service import ScanService
        from types import SimpleNamespace
        with self.db() as db:
            db.execute('ALTER TABLE scan_events ADD COLUMN symbol TEXT')
        scanner = ScanService(SimpleNamespace(connect_db=self.db),None)
        scanner.init()
        self.channel()
        monitor={'id':'m1','activated_at':0,'interval_seconds':300}
        plan={'id':'p1','version':1,'rules':[]}
        values=[{'time':1700000000,'close_time':1700000300,'match':True,'valid':True,'confirmed':True}]
        row={'symbol':'US.AAPL','period':'1d'}
        scanner.record(monitor,plan,row,values)
        scanner.record(monitor,plan,row,values)
        self.service.collect()
        with patch('urllib.request.OpenerDirector.open',return_value=io.BytesIO(b'{"code":0}')):
            self.service.deliver_one()
        self.assertEqual(len(self.service.records()),1)
        self.assertEqual(self.service.records()[0]['status'],'accepted')


if __name__ == '__main__':
    unittest.main()
