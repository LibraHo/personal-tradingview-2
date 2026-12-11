"""Replay delivery and recovery with independent SQLite databases and a simulated receiver."""
import concurrent.futures
import importlib.util
import json
import os
import sqlite3
import tempfile
import threading
import unittest
import urllib.error
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

from app import notifications


def reference():
    if not (root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')):
        return notifications
    path = Path(root) / 'app/notifications.py'
    spec = importlib.util.spec_from_file_location('app._original_notifications', path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def service(path, module, native):
    @contextmanager
    def connect():
        db = sqlite3.connect(path)
        db.row_factory = sqlite3.Row
        try:
            with db:
                yield db
        finally:
            db.close()
    obj = module.Notifications(connect, path) if native else module.Notifications(connect)
    with connect() as db:
        db.executescript('CREATE TABLE scan_events(cursor INTEGER PRIMARY KEY AUTOINCREMENT,event_id TEXT UNIQUE, monitor_id TEXT,payload TEXT); CREATE TABLE scan_monitors(id TEXT PRIMARY KEY,payload TEXT)')
        db.execute('INSERT INTO scan_monitors VALUES(?,?)', ('m', '{}'))
    obj.init()
    return obj


CLOCK = 1700000000


def seed(obj):
    channel = obj.save(dict(name='信号',url='https://offline.invalid',enabled=True,all_monitors=True, daily_limit=20))
    evt = dict(symbol='US.SPY', period='5m', event_id='event', monitor_id='m', confirmation='confirmed')
    with obj.db() as db:
        db.execute('INSERT INTO scan_events(event_id,monitor_id,payload) VALUES(?,?,?)',
                   (evt['event_id'], evt['monitor_id'], json.dumps(evt)))
    obj.collect()
    return channel


def state(obj):
    with obj.db() as db:
        receipts = db.execute('SELECT event_id,status,attempts,next_attempt,updated,error FROM notification_outbox ORDER BY rowid')
        return [tuple(row) for row in receipts], tuple(db.execute('SELECT last_attempt,budget_day,budget_used FROM notification_channels').fetchone())


class MonitorChannelBindings(unittest.TestCase):
    def test_monitor_job_and_delivery_summaries_match_the_persisted_history(self):
        def replay(path, module, native):
            obj = service(path, module, native)
            with obj.db() as db:
                db.execute('ALTER TABLE scan_monitors ADD COLUMN updated REAL DEFAULT 0')
                db.execute('CREATE TABLE scan_job_history(id TEXT PRIMARY KEY,payload TEXT,status TEXT,created REAL)')
                for i,ident in enumerate(('m','second','empty')):
                    payload = {'id':ident,'name':'自选 '+ident,'plan':{'live':i==1},'enabled':True}
                    db.execute('INSERT OR REPLACE INTO scan_monitors VALUES(?,?,?)',(ident,json.dumps(payload),i))
                for ident,enabled,all_monitors,confirmation in [('a',True,True,'all'),('b',True,False,'preview'),('c',False,True,'all')]:
                    channel=dict(id=ident, enabled=enabled, all_monitors=all_monitors, monitor_ids=['m'],confirmation=confirmation)
                    db.execute('INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,?,0)',
                               (ident,json.dumps(channel),'{"url":"fixture-only"}'))
                db.execute('INSERT INTO monitor_push_routes VALUES(?,?)',('second','{"b":{"after":3},"c":{"after":5}}'))
                db.execute('INSERT INTO monitor_push_routes VALUES(?,?)',('empty','{}'))
                for i,status in enumerate(('running','paused','queued','partial','interrupted','completed','other')):
                    job={'monitor_id':'m','id':str(i),'status':status,'done':i,'finished':7 if i in (3,4) else None}
                    db.execute('INSERT INTO scan_job_history VALUES(?,?,?,?)',(str(i),json.dumps(job),status,10 if i<2 else 0))
            return [obj.monitor_routes(),*[obj.monitor_routes(ident) for ident in ('m','second','empty','absent')]]

        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            expected=replay(root/'old',reference(),False)
            result=replay(root/'new',notifications,True)
            self.assertEqual(result,expected)
            self.assertEqual([(m['id'],m['push_channels']) for m in result[0]],[('empty',0),('second',1),('m',1)])
            first=result[1][0]
            self.assertEqual((first['active_job']['id'], first['last_completed_job']['id']),('1','4'))
            self.assertEqual(first['push_channel_ids'],['a','b','c'])
            self.assertNotIn('fixture-only',str(result))

    def test_write_and_signal_share_the_callers_transaction(self):
        def replay(path, module, native):
            obj = service(path, module, native)
            snapshots = []
            with obj.db() as db, patch.object(module, 'format_event', side_effect=lambda e: {'signal':e['event_id']}), \
                    patch.object(module, 'start_message', return_value={'started':True}), patch.object(module.time,'time',return_value=CLOCK):
                for name,enabled,wildcard,mode in [('a',True,True,'confirmed'),('b',True,False,'preview'),('休',False,True,'all')]:
                    data=dict(id=name,enabled=enabled,all_monitors=wildcard,monitor_ids=[],confirmation=mode)
                    db.execute("INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,'{}',0)",(name,json.dumps(data)))
                def remember(value):
                    configs=[tuple(r) for r in db.execute('SELECT * FROM monitor_push_routes ORDER BY rowid')]
                    outbox=[tuple(r) for r in db.execute('SELECT channel_id,event_id,message,status FROM notification_outbox ORDER BY rowid')]
                    snapshots.append((value,configs,outbox))
                def send(i,confirmed,monitor='m'):
                    event={'event_id':str(i),'monitor_id':monitor,'confirmation':'confirmed' if confirmed else 'preview'}
                    db.execute('INSERT OR IGNORE INTO scan_events VALUES(?,?,?,?)',(i,str(i),monitor,json.dumps(event)))
                    remember(module.queue_scan_signal(db,event,i))
                def bind(ids,start=False):
                    try:
                        value=module.set_monitor_routes(db,'m',ids,new_monitor={'enabled':start})
                    except ValueError as error:
                        value=str(error)
                    remember(value)
                send(1,False)
                send(2,True)
                for invalid in (None,'bad',['a',9],['unknown'],['a']*101):
                    bind(invalid)
                bind(['b','a','b','休'],True)
                send(1,False)
                send(2,True)
                send(3,False)
                send(3,False)
                send(4,True,'other')
                bind(['休','b'])
                send(5,True)
                bind(['休'])
                send(6,True)
                bind([])
                send(7,True)
                db.execute('SAVEPOINT editor')
                bind(['a','b'],True)
                send(8,False)
                db.execute('ROLLBACK TO editor')
                remember('rolled back')
            return snapshots
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            expected=replay(root/'old',reference(),False)
            self.assertEqual(expected,replay(root/'new',notifications,True))
            self.assertEqual(expected[-1][1], [('m','{}')])
            self.assertEqual(expected[0][0],'信号类型未满足推送方案的确认条件')


@unittest.skipUnless(notifications._native_deliver, 'requires Rust receipt storage')
class ReceiptParity(unittest.TestCase):
    def test_delivery_and_recovery_keep_the_same_durable_state(self):
        def replay(path, module, native, responses):
            obj = service(path, module, native)
            current = [CLOCK]
            sent = []
            snapshots = []
            with patch.object(module.time, 'time', side_effect=lambda:current[0]):
                channel = seed(obj)
                for offset, response in responses:
                    current[0] = CLOCK + offset
                    def receive(creds, msg, config):
                        sent.append((current[0],msg))
                        if response == 'crash':
                            raise KeyboardInterrupt
                        if response == 'timeout':
                            raise TimeoutError()
                        if response in ('unroute', 'disable'):
                            if response == 'disable':
                                obj.save({**channel,'enabled':False},channel['id'])
                            else:
                                with obj.db() as db:
                                    module.set_monitor_routes(db, 'm', [])
                            raise module.Rejected('订阅变更')
                        if response == 'reject':
                            raise module.Rejected('配额不足')
                        if isinstance(response, int):
                            raise urllib.error.HTTPError('https://offline.invalid',response,'',{},None)
                    with patch.object(module,'send_webhook',side_effect=receive):
                        if response == 'restart':
                            obj.init(recover=True)
                        else:
                            try:
                                obj.deliver_one()
                            except KeyboardInterrupt:
                                pass
                    snapshots.append(state(obj))
            return snapshots,sent
        cases = [
            [(0,'reject'),(59,'ok'),(60,503),(179,'ok'),(180,'ok')],
            [(0,429),(60,502),(180,504),(86400,'ok')],
            [(0,404),(86400,'ok')], [(0,'timeout'),(86400,'restart')],
            [(0,'crash'),(10,'restart'),(86400,'ok')], [(0,'unroute')], [(0,'disable')],
        ]
        with tempfile.TemporaryDirectory() as directory:
            for i, case in enumerate(cases):
                with self.subTest(case=case):
                    path = Path(directory)
                    expected = replay(path/f'v1-{i}',reference(),False,case)
                    self.assertEqual(replay(path/f'v2-{i}',notifications,True,case),expected)

    def test_collection_rolls_back_and_resumes_in_pages_of_500(self):
        def replay(path, module, native):
            obj = service(path, module, native)
            with patch.object(module.time, 'time', return_value=CLOCK):
                seed(obj)
                with obj.db() as db:
                    for i in range(1, 508):
                        event = dict(symbol='US.BRK.B', period='1d', monitor_id='m',
                                     confirmation='confirmed' if i%3 else 'preview', event_id=f'e{i}')
                        db.execute('INSERT INTO scan_events(event_id,monitor_id,payload) VALUES(?,?,?)',
                                   (event['event_id'], 'm', json.dumps(event)))
                def snapshot():
                    with obj.db() as db:
                        return (db.execute('SELECT cursor FROM notification_channels').fetchone()[0],
                                [tuple(r) for r in db.execute('SELECT event_id,message FROM notification_outbox ORDER BY rowid')])
                first = snapshot()
                original = module.format_event
                def interrupted(event):
                    if event['event_id'] == 'e100':
                        raise RuntimeError('fixture render failure')
                    return original(event)
                with patch.object(module, 'format_event', side_effect=interrupted):
                    with self.assertRaisesRegex(RuntimeError,'fixture render failure'):
                        obj.collect()
                self.assertEqual(snapshot(), first)
                obj.collect()
                middle = snapshot()
                obj.collect()
                final = snapshot()
                obj.collect()
                self.assertEqual(snapshot(), final)
                return middle, final
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            expected = replay(path/'old', reference(), False)
            result = replay(path/'new', notifications, True)
            self.assertEqual(result, expected)
            self.assertEqual([stage[0] for stage in result], [501, 508])

    def test_competing_workers_claim_once_and_release_the_lock_during_send(self):
        with tempfile.TemporaryDirectory() as directory:
            obj = service(Path(directory)/'alerts',notifications,True)
            called = threading.Event()
            release = threading.Event()
            def receiver(*args):
                called.set()
                if not release.wait(5):
                    raise TimeoutError('competing claim held the writer')
            with patch.object(notifications.time,'time',return_value=CLOCK):
                seed(obj)
                with patch.object(notifications,'send_webhook',side_effect=receiver) as send, \
                     concurrent.futures.ThreadPoolExecutor(max_workers=2) as workers:
                    first = workers.submit(obj.deliver_one)
                    try:
                        self.assertTrue(called.wait(5))
                        workers.submit(obj.deliver_one).result(timeout=3)
                        self.assertEqual(state(obj)[0][0][1:3],('sending',1))
                    finally:
                        release.set()
                    first.result(timeout=5)
                    send.assert_called_once()
                self.assertEqual(state(obj)[0][0][1:3],('accepted',1))


class NotificationMessageParity(unittest.TestCase):
    def test_frozen_event_text_timestamps_links_and_unicode_truncation(self):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('frozen notification source required')
        with patch.dict(os.environ, NAS_MARKET_V1_REFERENCE=root):
            old = reference()
        stamps = [None, False, True, 0, -0.0000005, 0.9999995, 1700000000.9999998,
                  -2208988800, 678000000, ' 1_700_000_000 ', 'nan', '未知', 2**120, 10**90, [], [0]]
        for origin in ('', 'https://[::1]:9443/desk', 'http://example.invalid'):
            with patch.dict(os.environ, PUBLIC_TRADING_URL=origin):
                for symbol, period, mode in [('US.A B+~*','5m','all'),('SH.600000','5m','extended'),('US.'+'字😀'*90,'1d',None)]:
                    for delayed, confirmed in [('delayed','confirmed'),('realtime','preview')]:
                        for i, stamp in enumerate(stamps):
                            event = dict(symbol=symbol, period=period, session_mode=mode, delivery_kind=delayed,
                                         confirmation=confirmed, time=stamp, detected_at=stamps[~i], event_id=str(i),
                                         monitor_name='复核' if i%2 else '',monitor_id='已有'+str(i),
                                         name='界😀'*6200 if i==5 else ('标的' if i%3 else None))
                            with self.subTest(origin=origin,symbol=symbol[:12],i=i):
                                self.assertEqual(notifications.format_event(event), old.format_event(event))
        self.assertEqual(notifications.format_event({}), old.format_event({}))

    def test_activation_notice_agrees_on_weekdays_sessions_and_expiry(self):
        from datetime import datetime
        from zoneinfo import ZoneInfo
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('frozen monitor source required')
        with patch.dict(os.environ, NAS_MARKET_V1_REFERENCE=root):
            old = reference()
        dates = ['1988-04-17T02:30', '2006-10-29T01:30', '2026-03-08T01:30',
                 '2026-11-01T01:30','2026-12-31T23:50']
        for date in dates:
            now = datetime.fromisoformat(date).replace(tzinfo=ZoneInfo('America/New_York')).timestamp()
            for tz in ('Asia/Shanghai','America/New_York','UTC','US/Eastern','Pacific/Apia','Australia/Lord_Howe'):
                for scope in ({}, {'market':'US'}, {'kind':'symbols','symbols':['SH.600000']}):
                    for mode in ('always','once','until'):
                        monitor = dict(name='夜盘 🕑', plan={'periods':['120m','1d'],'scope':scope},
                                       activated_at=now, interval_seconds=120,
                                       validity={'mode':mode,'expires_at':now+.9999998})
                        for schedule in (None, {'timezone':tz,'times':['23:45','01:30','02:30','16:00','00:00'],
                                                'weekdays':[6,0,4]}):
                            monitor['schedule']=schedule
                            for windows in ({}, {'US':[{'start':'23:45','end':'02:30','timezone':tz}],
                                                 'CN':[{'start':'00:30','end':'01:30','timezone':tz},
                                                       {'start':'21:00','end':'04:00'}]}):
                                monitor['session_windows']=windows
                                with self.subTest(date=date,tz=tz,scope=scope,mode=mode):
                                    self.assertEqual(notifications.start_message(monitor),old.start_message(monitor))

    def test_operator_destinations_against_installed_url_parser(self):
        import urllib.parse
        from nasmarket_scan_native import operator_webhook_url
        for base in ('http://', 'HTTPS://', 'http:/', 'https:\n//'):
            for host in ('example.invalid','localhost','','@host',':@host','u@host','@u@host',
                         '[::1]','[127.0.0.1]','[fe80::1%25eth0]','[vA.local]','[vA.]','x[::1]',
                         '[::1]trailing','[::1','x]','local host','host＠example','例子.example'):
                for port in ('',':',':00065535',':65536',':+42',':foo'):
                    for tail in ('','/path','?x=y','#','#x','/%2f#'):
                        url=base+host+port+tail
                        try:
                            parsed=urllib.parse.urlsplit(url)
                            valid=(parsed.scheme in ('http','https') and bool(parsed.hostname)
                                   and not (parsed.username or parsed.password or parsed.fragment))
                            _=parsed.port
                            valid=bool(valid and url.isascii() and all(33<=ord(c)<=126 for c in url))
                        except ValueError:
                            valid=False
                        self.assertEqual(operator_webhook_url(url),valid,url)
