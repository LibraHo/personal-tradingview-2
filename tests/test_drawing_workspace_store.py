"""Exercise native workspace transactions through both the browser and drawing API."""
import json
import os
import sqlite3
import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from threading import Barrier
from unittest.mock import patch

from fastapi import FastAPI
from fastapi.testclient import TestClient
from app import drawing_api


class WorkspaceTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        token = 'cloud-drawing-fixture-with-32-characters'
        env = patch.dict(os.environ, {'DRAWING_API_TOKEN': token})
        env.start()
        self.addCleanup(env.stop)
        self.headers = {'Authorization': 'Bearer ' + token}

    def connection(self, name):
        path = Path(self.tmp.name) / name

        @contextmanager
        def connect():
            db = sqlite3.connect(path, timeout=5)
            try:
                db.execute('PRAGMA journal_mode=WAL')
                with db:
                    yield db
            finally:
                db.close()

        with connect() as db:
            db.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
        return path, connect

    def test_large_workspace_roundtrip(self):
        path, connect = self.connection('large.db')
        store = drawing_api.WorkspaceStore(connect, lambda: path)
        value = {'symbols': ['US.QQQ'], 'extra': 'x' * 180000}
        store.save_browser(value, None)
        with connect() as db:
            self.assertGreater(len(db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()[0]), 180000)
        with self.assertRaises(Exception) as caught:
            store.save_browser({'extra': 'x' * 1100000}, None)
        self.assertEqual(caught.exception.status_code, 413)

    def test_http_objects_and_browser_conflict_match_frozen_workspace(self):
        if not (root := os.getenv('NAS_MARKET_V1_REFERENCE')):
            self.skipTest('requires frozen V1')
        spec = spec_from_file_location('app._v1_drawing_store', Path(root)/'app/drawing_api.py')
        legacy = module_from_spec(spec)
        spec.loader.exec_module(legacy)

        def replay(module, name):
            path, connect = self.connection(name)
            app = FastAPI()
            if module is legacy:
                module.install(app, connect)
                def save(value, expected):
                    with connect() as db:
                        return module.save_browser_workspace(db, value, expected)
            else:
                store = module.install(app, connect, lambda: path)
                save = store.save_browser
            client = TestClient(app)
            responses = []
            key = 'US.AAPL:5m'
            base = {'symbols':['US.AAPL'], 'drawings':{key:[17.5]}, '扩展':{'a':[1,2]}}
            responses.append(save(base, None))
            def request(method, url, body=None, revision=None):
                headers = dict(self.headers)
                if revision is not None:
                    headers['If-Match'] = str(revision)
                response = client.request(method, '/api/drawings/'+url, json=body, headers=headers)
                responses.append((response.status_code,response.json()))
            args = {'symbol':'US.AAPL','period':'5m','kind':'horizontal'}
            request('POST','objects',dict(args,id='agent',price=23,timeframeScope='all'),1)
            request('POST','objects',dict(args,id='agent',price=23,timeframeScope='all'),2)
            request('PATCH','objects/agent?symbol=US.AAPL&period=5m&kind=horizontal',{'price':24},1)
            responses.append(save({**base,'layout':3},1))
            request('PUT','visibility',dict(symbol='US.AAPL',period='5m',hidden=True),2)
            request('GET','objects?symbol=US.AAPL&period=15m')
            request('DELETE','objects/agent?symbol=US.AAPL&period=5m&kind=horizontal',revision=3)
            with connect() as db:
                return responses, list(db.execute('SELECT * FROM settings ORDER BY key'))
        self.assertEqual(replay(drawing_api,'current'), replay(legacy,'reference'))

    @unittest.skipUnless(drawing_api._drawing_workspace, 'native drawing store required')
    def test_conflict_race_and_both_rows_roll_back_on_failure(self):
        path, connect = self.connection('race')
        app = FastAPI()
        store = drawing_api.install(app, connect, lambda: path)
        client = TestClient(app)
        gate = Barrier(2, timeout=5)
        def create(index):
            gate.wait()
            return client.post('/api/drawings/objects',headers={**self.headers,'If-Match':'0'},
                               json=dict(kind='horizontal', id='line'+str(index), symbol='US.AAPL', period='5m',price=33))
        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(create, range(2)))
        self.assertEqual(sorted(r.status_code for r in results), [201,409])
        original = store.get(False, -1)
        self.assertEqual(original['drawing_revision'], 1)
        with connect() as db:
            db.execute("""CREATE TRIGGER fail_revision BEFORE UPDATE ON settings
                          WHEN NEW.key='drawing_revision' BEGIN SELECT RAISE(ABORT,'revision failed'); END""")
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'revision failed'):
            store.save_browser({'layout':4},1)
        self.assertEqual(store.get(False,-1), original)
        with connect() as db:
            db.execute("UPDATE settings SET value='invalid JSON' WHERE key='workspace'")
        self.assertEqual(store.get(True,1),{'changed':False,'drawing_revision':1})
        with self.assertRaises(json.JSONDecodeError):
            store.get(False,-1)

    def test_http_preconditions_validation_and_legacy_revisions(self):
        if not (root := os.getenv('NAS_MARKET_V1_REFERENCE')):
            self.skipTest('requires frozen V1')
        spec = spec_from_file_location('app._drawing_routes_reference', Path(root)/'app/drawing_api.py')
        old = module_from_spec(spec)
        spec.loader.exec_module(old)
        def run(module, name):
            path, connect = self.connection(name)
            app = FastAPI()
            if module is old:
                module.install(app, connect)
            else:
                module.install(app, connect, lambda: path)
            start = 2**75 + 1
            with connect() as db:
                db.execute("INSERT INTO settings VALUES('drawing_revision', ?)", (str(start),))
            client = TestClient(app)
            result = []
            def record(method, route, body=None, rev=None):
                headers = dict(self.headers)
                if rev is not None:
                    headers['If-Match'] = rev
                res = client.request(method, '/api/drawings/' + route, json=body, headers=headers)
                result.append((res.status_code, res.content))
                return res
            item = dict(symbol='SH.１２３４５６', period='5m', kind='horizontal', id='cloud.id', price=2**54+1)
            record('GET','capabilities')
            for update in ({'symbol':False,'unexpected':1},{'kind':[]},{'symbol':'US.é'},{'period':'2s'},{'id':'😃'},{'price':0}):
                record('POST','objects',dict(item,**update),'0')
            record('POST','objects',item,'0')
            record('POST','objects',item,'"' + str(start) + '"')
            record('POST','objects',item)
            record('POST','objects',{**item, 'price':4})
            opts = '?symbol=SH.１２３４５６&period=5m&kind=horizontal'
            record('PATCH','objects/missing'+opts,{'id':'other'})
            record('PATCH','objects/cloud.id'+opts,{'id':'other'})
            record('PATCH','objects/cloud.id'+opts,{'color':'#17aabe'},'W/"' + str(start+1) + '"')
            record('PATCH','objects/cloud.id'+opts,{'timeframeScope':'all'})
            for code in ('SH.１２３４５６','SH.BK12','SZ.LIST42','SZ.LIST１２','SH.²²²²²²','US.0001','US.A_B'):
                for period in ('15m','5m','no'):
                    record('GET','objects?symbol='+code+'&period='+period)
            for hidden in (None,1,False,True):
                record('PUT','visibility',{'symbol':item['symbol'],'period':'5m','hidden':hidden})
            record('DELETE','objects/cloud.id'+opts)
            record('DELETE','objects/cloud.id'+opts)
            with connect() as db:
                return result, list(db.execute('SELECT * FROM settings ORDER BY key'))
        self.assertEqual(run(old, 'old-http'), run(drawing_api, 'rust-http'))
