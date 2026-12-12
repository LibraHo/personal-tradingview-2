"""Read the same V1 review database through both HTTP dashboard implementations."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from datetime import date, timedelta
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
from threading import Barrier, Event
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from fastapi import FastAPI
from fastapi.testclient import TestClient
from app import review


class DashboardStoreTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)/'复盘.sqlite'
        @contextmanager
        def connect():
            db = sqlite3.connect(self.path)
            db.row_factory = sqlite3.Row
            try:
                with db:
                    yield db
            finally:
                db.close()
        self.connect = connect
        self.old = review
        if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = spec_from_file_location('app._v1_dashboard', Path(root)/'app/review.py')
            self.old = module_from_spec(spec)
            spec.loader.exec_module(self.old)
        legacy, current = FastAPI(), FastAPI()
        self.old.install(legacy, connect)
        review.install(current, connect, database_path=lambda: self.path)
        self.legacy, self.current = TestClient(legacy), TestClient(current)
        self.addCleanup(self.legacy.close)
        self.addCleanup(self.current.close)
        with connect() as db:
            review.init_schema(db)
            for i in range(50):
                day = str(date(2024,12,10)+timedelta(days=i))
                for market in ('US','CN'):
                    code = 'SH.600000' if market=='CN' else 'US.AAPL'
                    r = dict(market=market, day=day, traded=i%3!=0, symbols=[{'symbol':code}],
                             violations=[{'id':k,'title':f'{day}标题'} for k in ('gone',market.lower()+'-default-2')][:i%3],
                             context='[['+code+']] [[us.aapl|苹果]] [[sh.600000|浦发]]', reason='[[us.x|  X  ]]',
                             lesson='测试', plan='[[SH.600001]] [[US.Y]]', old_extra=2**100)
                    db.execute('INSERT INTO review_days VALUES(?,?,?)',(market,day,json.dumps(r)))
            for week in ('2024-12-23','2024-12-30','2025-01-06'):
                db.execute('INSERT INTO review_weeks VALUES(?,?,?)',('US',week,json.dumps({'summary':week})))

    def compare(self, market, day):
        params={'market':market,'day':day}
        compat = patch.object(review, '_native_mentions', None) if self.old is review else nullcontext()
        with compat:
            reference=self.legacy.get('/api/review/dashboard', params=params)
        response=self.current.get('/api/review/dashboard', params=params)
        self.assertEqual(response.status_code, reference.status_code)
        self.assertEqual(response.json(), reference.json())

    def test_selected_days_month_history_and_weekly_ranking(self):
        for day in ('2024-12-01','2024-12-31','2025-01-01','2025-01-07','2025-01-31','2025-02-01'):
            for market in ('CN','US'):
                self.compare(market,day)

    def test_uncommitted_and_legacy_encoded_rows(self):
        with self.connect() as db:
            db.execute("UPDATE review_days SET value='uncommitted' WHERE day='2025-01-01'")
            self.compare('CN','2025-01-01')
            db.rollback()
            raw=db.execute("SELECT value FROM review_days WHERE market='CN' AND day='2025-01-01'").fetchone()[0]
            db.execute("UPDATE review_days SET value=? WHERE market='CN' AND day='2025-01-01'",(raw.encode('utf-16'),))
        self.compare('CN','2025-01-01')

    def test_embedded_dashboard_and_export_keep_the_callers_snapshot(self):
        from app import ledger
        with self.connect() as db:
            ledger.schema(db)
            db.commit()
            db.execute("BEGIN")
            row = db.execute("SELECT value FROM review_days WHERE market='CN' AND day='2025-01-01'").fetchone()
            entry = dict(json.loads(row[0]), reason='[[SH.600005|临时]]')
            db.execute("UPDATE review_days SET value=? WHERE market='CN' AND day='2025-01-01'",
                       (json.dumps(entry).encode('utf-16'),))

            # The embedded reader must see the uncommitted row and leave it reversible.
            annotated = review.day_with_mentions(entry)
            dates = review.review_dates(entry['day'])
            result = review.review_embedded_dashboard(db, 'CN', dates, review.day_with_mentions)
            self.assertEqual(result['entry'], annotated)
            page = review.review_embedded_days(db, 'CN', '2024-12-01', '2025-01-01',
                                              '2025-01-02', 1, review.day_with_mentions)
            self.assertEqual(page, {'items': [annotated], 'next_before': '2025-01-01'})
            archive = review.review_embedded_export(db, 'CN', lambda: 123, ledger.export_book, review.day_with_mentions)
            self.assertIn(annotated, archive['days'])
            self.assertEqual(archive['exported_at'], 123)
            self.assertTrue(db.in_transaction)
            db.rollback()
            self.assertEqual(db.execute("SELECT value FROM review_days WHERE market='CN' AND day='2025-01-01'").fetchone()[0],
                             row[0])

    def test_export_never_mixes_ledger_and_journal_snapshots(self):
        from app import ledger
        stop,started=Event(),Event()
        with self.connect() as db:
            db.execute('PRAGMA journal_mode=WAL')
            ledger.schema(db)
            db.execute("INSERT INTO ledger_accounts VALUES ('US','sample','date',1,'0')")
            db.execute("INSERT INTO review_weeks VALUES ('US','2025-02-03',?)",(json.dumps({'epoch':'0'}),))
        def write():
            with self.connect() as db:
                epoch=0
                while not stop.is_set():
                    epoch+=1
                    with db:
                        db.execute("UPDATE ledger_accounts SET source=? WHERE account='sample'",(str(epoch),))
                        db.execute("UPDATE review_weeks SET value=? WHERE week='2025-02-03'",(json.dumps({'epoch':str(epoch)}),))
                    started.set()
                    stop.wait(.002)
        with ThreadPoolExecutor(1) as pool:
            writer=pool.submit(write)
            try:
                self.assertTrue(started.wait(5))
                for _ in range(8):
                    reply=self.current.get('/api/review/export?market=US')
                    self.assertEqual(reply.status_code,200)
                    result=reply.json()
                    self.assertEqual(result['ledger']['accounts'][0]['source'],result['weeks'][-1]['epoch'])
            finally:
                stop.set()
                writer.result(timeout=5)

    def test_daily_weekly_writes_and_rejected_edits_match_v1(self):
        # Reopen each server on the same initial rows, including ledger references.
        from app import ledger
        from app.scan_api import issue_token
        ident = 'b'*32
        with self.connect() as db:
            ledger.schema(db)
            db.execute("INSERT INTO ledger_plans VALUES ('US',?,'US.AAPL',1,'2025-01-01','{}')", (ident,))
            db.execute('CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0)')
        headers = {'Authorization': 'Bearer '+issue_token(self.connect, 'fixture', ['review:write','review:read'])['token']}
        day = '/api/v1/review/days/2025-02-03?market=US'
        week = '/api/review/weeks/2025-02-05?market=US'
        link = '[[plan:'+ident+'|计划]]'
        def exercise(client):
            outputs = []
            def request(method, path, payload):
                r = client.request(method,path,headers=headers,json=payload)
                outputs.append((r.status_code,r.json()))
            request('PUT',day,{'revision':0,'traded':True,'violations':['us-default-1','us-default-1'],
                    'symbols':[{'symbol':' us.aapl ','name':' 苹果 '}], 'lesson':link+' [[us.aapl|苹果]]'})
            request('PATCH',day,{'revision':1,'context':'[[plan:'+ident+'|旧名]]'})
            request('PATCH',day,{'revision':2,'lesson':'[[fill:'+'1'*32+']]'})
            request('PATCH',day,{'revision':1,'traded':False})
            request('PUT',week,{'revision':0,'focus_rule_id':'us-default-1','action':link})
            request('PUT',week,{'revision':1,'focus_rule_id':'cn-default-1'})
            with self.connect() as db:
                refs=[tuple(r) for r in db.execute('SELECT * FROM review_ledger_refs ORDER BY day,journal_kind,kind,record_id')]
                days=[json.loads(r[0]) for r in db.execute("SELECT value FROM review_days WHERE day='2025-02-03'")]
                weeks=[json.loads(r[0]) for r in db.execute("SELECT value FROM review_weeks WHERE week='2025-02-03'")]
                db.execute("DELETE FROM review_days WHERE day='2025-02-03'")
                db.execute("DELETE FROM review_weeks WHERE week='2025-02-03'")
                db.execute('DELETE FROM review_ledger_refs')
            return outputs,refs,days,weeks
        with patch('time.time',return_value=1738580000.25):
            expected = exercise(self.legacy)
            actual = exercise(self.current)
        self.assertEqual(actual, expected)
        self.assertEqual([r[0] for r in actual[0]],[200,200,422,409,200,422])
        self.assertEqual(len(actual[1]),2)

    def test_ledger_pages_fill_matching_and_complete_export_match_v1(self):
        from app import ledger
        ref=ledger
        if root:=os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec=spec_from_file_location('app._v1_ledger_book',Path(root)/'app/ledger.py')
            ref=module_from_spec(spec)
            spec.loader.exec_module(ref)
        prefix='2025-01-01T10:'
        with self.connect() as db:
            ledger.schema(db)
            for i in range(8):
                sym=('US.AAPL','US.MSFT')[i%2]
                for rev in (1,2,3):
                    plan={'id':str(i),'symbol':sym,'revision':rev,'extra':'旧版本'}
                    db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',
                               ('US',str(i),sym,rev,'2025-01-0'+str(i+1),json.dumps(plan)))
            for i,(source,clock) in enumerate([('manual','00:00.000000'),('opend','00:59.999999'),
                    ('broker:fixture','01:00.000000'),('broker:fixture','00:30.000000'),('manual','00:40.000000')]):
                fill=dict(id='f'+str(i),market='US',account='account',symbol='US.AAPL',code='US.AAPL',kind='stock',
                          at=prefix+clock+'+00:00',source=source,side='BUY',qty=1 if i==0 else 1.0,price=11.5,
                          expiry=None,strike=None,right=None,broker_status='CANCELLED' if i==3 else 'OK',broker_id=None)
                ledger.write_fill(db,fill)
            db.execute("UPDATE ledger_fills SET alias_of='f0' WHERE id='f4'")
            for code,qty,kind in [('US.AAPL',2,'stock'),('US.MSFT',0,'stock'),('US.AAPL260101C1000',1,'option')]:
                position=dict(symbol='US.AAPL',code=code,qty=qty,kind=kind)
                db.execute('INSERT INTO ledger_positions VALUES(?,?,?,?,?,?)',('US','account',code,'US.AAPL','date',json.dumps(position)))
            db.execute('INSERT INTO ledger_accounts VALUES(?,?,?,?,?)',('US','account','date',1,'opend'))
            db.execute('INSERT INTO ledger_accounts VALUES(?,?,?,?,?)',('US','legacy','date','true','import'))
        for symbol in ('','US.AAPL','US.MSFT'):
            for kind in ('','option','stock'):
                for limit,offset in ((1,0),(2,1),(3,2),(20,99)):
                    params=dict(market='US',offset=offset,limit=limit)
                    if symbol:params['symbol']=symbol
                    if kind:params['kind']=kind
                    with self.connect() as db:
                        expected=ref.get_book(db,'US',symbol or None,limit,offset,kind or None)
                    actual=self.current.get('/api/review/ledger/book',params=params)
                    self.assertEqual(actual.json(),expected)
        with patch('time.time',return_value=1738580000.25):
            actual=self.current.get('/api/review/export?market=US').json()
            expected=self.legacy.get('/api/review/export?market=US').json()
        self.assertEqual(actual,expected)
        f0=next(f for f in actual['ledger']['fills'] if f['id']=='f0')
        self.assertEqual((f0['aliases'],f0['candidate_ids']),(['f4'],['f1']))

    def test_native_list_and_single_day_match_v1_token_routes(self):
        from app.scan_api import issue_token
        with self.connect() as db:
            db.execute('CREATE TABLE scan_tokens(id TEXT PRIMARY KEY, digest TEXT UNIQUE, name TEXT, scopes TEXT, created REAL, revoked INTEGER DEFAULT 0)')
        token = issue_token(self.connect, 'fixture', ['review:read'])['token']
        headers = {'Authorization': 'Bearer '+token}
        for path in ('rules', 'rules?active=false', 'days?limit=1', 'days?limit=17&before=2025-01-03',
                     'days?start=2025-01-12&end=2025-01-15', 'days/2025-01-01', 'days/2025-08-01'):
            endpoint = '/api/v1/review/'+path+('&' if '?' in path else '?')+'market=CN'
            expected = self.legacy.get(endpoint, headers=headers)
            actual = self.current.get(endpoint, headers=headers)
            self.assertEqual((actual.status_code, actual.json()), (expected.status_code, expected.json()))
            self.assertEqual(self.current.get(endpoint).status_code, 401)

    def test_duplicate_title_and_simultaneous_revision(self):
        def race(request):
            gate = Barrier(2, timeout=5)
            def run(i):
                gate.wait()
                return request(i)
            with ThreadPoolExecutor(2) as pool:
                results = list(pool.map(run, range(2)))
            self.assertEqual(sorted(r.status_code for r in results), [200,409])
            return next(r.json() for r in results if r.status_code==200)
        with self.connect() as db:
            mode = db.execute('PRAGMA journal_mode').fetchone()[0]
        created = race(lambda _: self.current.post('/api/review/rules?market=CN',json={'title':'并发纪律'}))
        with self.connect() as db:
            self.assertEqual(db.execute('PRAGMA journal_mode').fetchone()[0], mode)
        path = '/api/review/rules/'+created['id']+'?market=CN'
        edited = race(lambda i:self.current.put(path,json={'title':'修订'+str(i),'revision':1,'active':False}))
        self.assertEqual((edited['revision'],edited['active']), (2,False))
        self.assertEqual(self.current.put(path,json={'title':'修订','revision':1,'active':True}).status_code,409)
        self.compare('CN','2025-01-01')

    def test_mention_boundaries_and_original_fields(self):
        for market in ('CN','US'):
            for size in (0,1,79,80,81,120):
                rec=dict(market=market, context='[[us.x]] [[[US.x|'+'名'*size+']]] [[sH.600001| 名 ]]',
                         reason='[[US.X|后补名称]] [[US.Z|a|b]] [[SH.600001|后补]]',lesson='[[US.A|\nX]]',
                         plan='[[US.K]] [[BJ.000001|京]] [[us.ab.cd|\x1c甲\x1f]]')
                with patch.object(review, '_native_mentions', None):
                    expected=self.old.day_with_mentions(rec)
                self.assertEqual(review.day_with_mentions(rec),expected)
