"""Read the same V1 review database through both HTTP dashboard implementations."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, nullcontext
from datetime import date, timedelta
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
from threading import Barrier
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
        created = race(lambda _: self.current.post('/api/review/rules?market=CN',json={'title':'并发纪律'}))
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
