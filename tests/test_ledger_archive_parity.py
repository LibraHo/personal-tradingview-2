"""Compare complete account snapshots, corrections, cancellations and their atomic commit with V1."""
import importlib
import itertools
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


class ArchiveParity(unittest.TestCase):
    def replay(self,module,path):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db:
                db.row_factory=sqlite3.Row
                with db:yield db
        app=FastAPI()
        router=APIRouter(prefix='/api/v1/review')
        opts={'read_path':lambda db:path} if module is ledger else {}
        module.install(app,router,connect,**opts)
        app.include_router(router)
        trace=[]
        sequence=itertools.count(1)
        stock={'symbol':'US.AAPL','code':'US.AAPL','kind':'stock'}
        other={**stock,'symbol':'US.MSFT','code':'US.MSFT'}
        position={**stock,'qty':2,'cost':.000001}
        flat={**other,'qty':0,'cost':None}
        stamp='2024-01-08T12:00:00-05:00'
        later='2024-01-08T12:00:01-05:00'
        oldest='2020-01-01T00:00:00Z'
        deal={**stock,'qty':2,'price':.000001,'side':'BUY','at':stamp,'broker_id':'one'}
        with ExitStack() as stack:
            client=stack.enter_context(TestClient(app,raise_server_exceptions=False))
            stack.enter_context(patch.object(module.uuid,'uuid4',side_effect=lambda:uuid.UUID(int=next(sequence))))
            if module is ledger:
                native=stack.enter_context(patch.object(module,'_native_archive',wraps=module._native_archive))

            def snapshot():
                with connect() as db:
                    trace.append(tuple(tuple(map(tuple,db.execute('SELECT * FROM '+table+' ORDER BY rowid'))) for table in
                        ('ledger_positions','ledger_accounts','ledger_snapshot_receipts','ledger_fills','ledger_cancelled')))
            def manual(rows,complete,at=stamp,source='screenshot',expected=200):
                response=client.post('/api/review/ledger/positions?market=US',json=dict(
                    rows=rows,complete=complete,as_of=at,source=source,account='desk'))
                self.assertEqual(response.status_code,expected,response.text)
                trace.append((response.status_code,response.json()))
                snapshot()
            manual([position],False)
            manual([position],False)
            manual([position],False,source='manual',expected=409)
            manual([],True,expected=409)
            manual([flat,position],True)
            manual([flat,position],True)
            manual([position],False)
            manual([dict(flat,qty=3)],False,expected=409)
            manual([position],True,oldest,expected=409)
            manual([],True,later)
            manual([position,position],True,expected=422)
            manual([position],False)

            def broker(rows,fills,at=stamp,provider='opend'):
                kwargs={'database_path':lambda:path} if module is ledger else {}
                try:
                    result=module.ingest_broker(connect,'fixture',at,rows,fills,provider=provider,**kwargs)
                except Exception as exc:
                    result=(type(exc).__name__,getattr(exc,'status_code',None),str(exc))
                trace.append(result)
                snapshot()
                return result
            self.assertEqual(broker([position],[deal])['inserted'],1)
            self.assertEqual(broker([position],[deal])['unchanged'],1)
            self.assertEqual(broker([position],[dict(deal,price=5,broker_status='CHANGED')])['updated'],1)
            self.assertEqual(broker([position],[deal])['unchanged'],1)
            self.assertEqual(broker([], [dict(deal,broker_id='two')],oldest)['positions']['status'],'older_snapshot')
            self.assertEqual(broker([position],[dict(deal,broker_status='CANCELLED'),deal])['unchanged'],1)
            broker([position],[{'broker_id':'not-seen','broker_status':'CANCELLED'},dict(deal,broker_id='not-seen')])
            self.assertEqual(broker([position],[dict(deal,broker_id='other-source')],later,'test')['inserted'],1)
            # A late invalid fill must roll back the entire batch, including the new snapshot.
            broker([], [dict(deal,broker_id='rollback'),{'broker_id':'invalid'}], '2024-01-09T12:00:00Z')
            with connect() as db:
                self.assertIsNone(db.execute("SELECT id FROM ledger_fills WHERE broker_id='rollback'").fetchone())
                db.execute("CREATE TRIGGER reject_fill BEFORE UPDATE ON ledger_fills BEGIN SELECT RAISE(ABORT,'fixture failure'); END")
            self.assertEqual(broker([], [dict(deal,broker_id='two',broker_status='CHANGED',price=8)],
                                    '2024-01-09T12:00:00Z')[0],'IntegrityError')
            with connect() as db:
                db.execute('DROP TRIGGER reject_fill')
                raw=db.execute("SELECT value FROM ledger_fills WHERE broker_id='two'").fetchone()[0]
                db.execute("UPDATE ledger_fills SET value=? WHERE broker_id='two'",(raw.encode('utf-16'),))
            self.assertEqual(broker([], [dict(deal,broker_id='new'),dict(deal,broker_id='two',broker_status='CHANGED',price=8)],
                                    '2024-01-09T12:00:00Z')['updated'],1)
            if module is ledger:self.assertGreaterEqual(native.call_count,20)
        return trace

    def test_request_and_broker_replay(self):
        old=importlib.import_module(legacy().__package__+'.ledger')
        with tempfile.TemporaryDirectory() as tmp:
            a=self.replay(old,Path(tmp)/'v1.db')
            b=self.replay(ledger,Path(tmp)/'v2.db')
        for i,(x,y) in enumerate(zip(a,b,strict=True)):
            with self.subTest(i=i):self.assertEqual(x,y)
