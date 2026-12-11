"""Replay fill creation, linking, group reviews and broker reconciliation through both HTTP APIs."""
import importlib
import itertools
import json
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, ExitStack
from pathlib import Path
import sqlite3
import tempfile
import unittest
import uuid
from unittest.mock import patch

from fastapi import APIRouter, FastAPI
from fastapi.testclient import TestClient

from app import ledger
from test_order_preview_parity import legacy


class FillJournalParity(unittest.TestCase):
    def replay(self, module, path):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db:
                db.row_factory=sqlite3.Row
                with db:yield db
        router=APIRouter(prefix='/api/v1/review')
        app=FastAPI()
        module.install(app,router,connect,**({'read_path':lambda db:path} if module is ledger else {}))
        app.include_router(router)
        us=dict(symbol='US.AAPL',code='US.AAPL',kind='stock',at='2024-06-03T15:30:00Z',qty=.125,price=.000001,
                account='模拟 A',side='BUY',manual_confirm=True)
        trace=[]
        ids=itertools.count(1)
        with ExitStack() as stack:
            client=stack.enter_context(TestClient(app,raise_server_exceptions=False))
            stack.enter_context(patch.object(module.uuid,'uuid4',side_effect=lambda:uuid.UUID(int=next(ids))))
            stack.enter_context(patch.object(module,'now',return_value='2024-06-03T14:00:00.000000+00:00'))
            if module is ledger:
                native=[stack.enter_context(patch.object(module,k,wraps=getattr(module,k))) for k in
                        ('_native_manual_fill','_native_link_fill','_native_group_review','_native_reconcile')]
            def request(method,route,data,agent=False,market='US'):
                prefix='/api/v1/review/ledger/' if agent else '/api/review/ledger/'
                r=client.request(method,prefix+route,params={'market':market},json=data)
                return (r.status_code,r.text if r.status_code==500 else r.json())
            def record(*args, expected=None):
                status,body=request(*args)
                if expected is not None:self.assertEqual(status,expected,body)
                trace.append((status,body))
                with connect() as db:
                    trace.append(tuple(tuple(map(tuple,db.execute('SELECT * FROM '+table+' ORDER BY rowid'))) for table in
                                       ('ledger_requests','ledger_fills','ledger_cancelled')))
                return body
            def fill(key,**changes):return record('POST','fills',{**us,'request_id':key,**changes})
            trade_plan=dict(request_id='plan1',symbol=us['symbol'],period='5m',trigger='回踩',side='BUY')
            plan=record('POST','plans',trade_plan)['id']
            sell_plan=record('POST','plans',{**trade_plan,'request_id':'plan2','side':'SELL'})['id']
            wrong_symbol=record('POST','plans',{**trade_plan,'request_id':'plan3','symbol':'US.B'})['id']
            for entry in ({'manual_confirm':False},{'plan_id':'x'},{'plan_id':sell_plan},{'plan_id':wrong_symbol},
                          {'at':'2024-06-01T14:00:00Z','plan_id':plan}):
                fill('invalid',**entry)
            manual=fill('one',plan_id=plan)['id']
            fill('one',plan_id=plan)
            fill('one',qty=2)
            link='plans/'+plan+'/fills/'+manual
            record('DELETE',link,{'revision':1},True)
            record('DELETE',link,{'revision':2})
            record('PUT',link,{'revision':1})
            record('PUT',link,{'revision':2})
            fill('b1',broker_id='ref')
            fill('b2',broker_id='ref')
            fill('b3',broker_id='ref',price=100)
            for peer in ('other1','other2'):
                fill(peer,at='2024-06-03T15:32:00Z')
            a=fill('other1',at='2024-06-03T15:32:00Z')['id']
            b=fill('other2',at='2024-06-03T15:32:00Z')['id']
            foreign=fill('cross-account',account='另一个账户')['id']
            review={'revision':3,'execution':'执行','quality':'核对','note':'字段🌙'}
            review_url='fills/'+manual+'/review'
            record('PUT',review_url,{**review,'group_ids':[manual,a,foreign]})
            record('PUT',review_url,{**review,'group_ids':[manual,a,b,a],'group_revisions':{a:5}})
            record('PUT',review_url,{**review,'group_ids':[b,manual,a,b]})
            record('PUT',review_url,{**review,'revision':4,'group_revisions':{a:2,b:2}},True)
            record('PUT',review_url,{**review,'revision':5,'group_ids':[a],'group_revisions':{b:1}})
            with connect() as db:
                db.execute("CREATE TRIGGER refuse_peer BEFORE UPDATE ON ledger_fills WHEN OLD.id='"+a+"' BEGIN SELECT RAISE(ABORT,'fixture peer'); END")
            record('PUT',review_url,{**review,'revision':5,'group_ids':[a],'plan_id':None},expected=500)
            with connect() as db:db.execute('DROP TRIGGER refuse_peer')
            record('PUT',review_url,{**review,'revision':5,'group_ids':[a],'plan_id':None},expected=200)
            # Broker fixture and manual record differ by one second. Keep the old broker id addressable.
            with connect() as db:
                broker='f'*32
                row=json.loads(db.execute('SELECT value FROM ledger_fills WHERE id=?',(manual,)).fetchone()[0])
                module.write_fill(db,{**row,'id':broker,'source':'opend','broker_id':'fixture-broker','revision':1,
                                      'at':'2024-06-03T15:30:01.000000+00:00','review':None})
                db.execute('INSERT INTO ledger_cancelled VALUES(?,?)',(us['account'],'cancelled'))
            fill('cancelled',broker_id='cancelled')
            for args in [(manual,manual),(foreign,broker),(manual,broker),(manual,broker)]:
                record('POST','reconcile',dict(manual_id=args[0],opend_id=args[1]),True)
            record('PUT','plans/'+plan+'/fills/'+broker,{'revision':7},expected=200)
            record('PUT','fills/'+broker+'/review',{**review,'revision':8,'group_ids':[]})
            with connect() as db:
                raw=db.execute('SELECT value FROM ledger_fills WHERE id=?',(manual,)).fetchone()[0]
                db.execute('UPDATE ledger_fills SET value=? WHERE id=?',(raw.encode('utf-16'),manual))
            record('DELETE','plans/'+plan+'/fills/'+broker,{'revision':9},expected=200)
            with ThreadPoolExecutor(max_workers=4) as pool:
                jobs=[pool.submit(request,'POST','fills',{**us,'request_id':'race','price':14}) for _ in range(4)]
                trace.extend(j.result() for j in jobs)
            fill('race',price=14)
            if module is ledger:self.assertTrue(all(fn.call_count for fn in native))
        return trace

    def test_fill_writes_and_stored_json(self):
        original=importlib.import_module(legacy().__package__+'.ledger')
        with tempfile.TemporaryDirectory() as root:
            a=self.replay(original,Path(root)/'v1.db')
            b=self.replay(ledger,Path(root)/'v2.db')
        for i,(x,y) in enumerate(zip(a,b,strict=True)):
            with self.subTest(i=i):self.assertEqual(x,y)
