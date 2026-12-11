"""Check cross-version token use and the operator's API catalog on isolated inputs."""
import base64
from contextlib import closing, contextmanager
import hashlib
import importlib
import sqlite3
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from uuid import UUID

from fastapi import FastAPI,HTTPException
from app import api_management,scan_api
from test_order_preview_parity import legacy


class ScopedApiParity(unittest.TestCase):
    def test_issue_read_revoke_across_versions(self):
        old=importlib.import_module(legacy().__package__+'.scan_api')
        with tempfile.TemporaryDirectory() as tmp:
            @contextmanager
            def connect():
                with closing(sqlite3.connect(Path(tmp)/'market.db')) as db,db:
                    yield db
            with connect() as db:
                db.execute('CREATE TABLE scan_tokens (id TEXT PRIMARY KEY,digest TEXT UNIQUE,name,scopes,created,revoked)')
            for scopes in (['read'],['manage','tokens','review:read','read','review:write','manage']):
                for issuer,reader in ((old,scan_api),(scan_api,old)):
                    out=issuer.issue_token(connect,'fixture',scopes)
                    self.assertEqual(list(dict.fromkeys(scopes)),out['scopes'])
                    self.assertEqual(UUID(out['id']).version,4)
                    self.assertEqual(len(base64.urlsafe_b64decode(out['token']+'==')),40)
                    with connect() as db:
                        row=db.execute('SELECT digest,scopes,revoked FROM scan_tokens WHERE id=?',(out['id'],)).fetchone()
                    digest=hashlib.sha256(out['token'].encode()).hexdigest()
                    self.assertEqual(row,(digest,scan_api.dump(out['scopes']),0))
                    cred=SimpleNamespace(credentials=out['token'])
                    self.assertEqual(reader.token_scopes(connect,cred),out['scopes'])
                    with connect() as db:
                        db.execute('UPDATE scan_tokens SET revoked=1 WHERE id=?',(out['id'],))
                    with self.assertRaises(HTTPException) as error:
                        reader.token_scopes(connect,cred)
                    self.assertEqual((error.exception.status_code,error.exception.headers),(401,{'WWW-Authenticate':'Bearer'}))
            for scopes in (None,[],['read','other'],['tokens',False],{'read'},[{}]):
                for module in (old,scan_api):
                    with self.assertRaisesRegex(ValueError,'权限无效'):
                        module.issue_token(connect,'fixture',scopes)

    def test_catalog_schema_and_authentication_labels(self):
        old=importlib.import_module(legacy().__package__+'.api_management')
        def schema():
            paths=['/','/docs','/health','/api/trade/login','/api/trade/setup','/api/trade/auth','/api/quotes',
                   '/api/v1/tokens','/api/v1/events','/api/v1/review/days','/api/drawings/objects',
                   '/api/trade/api-management/tokens','/api/trade/commit']
            return {'paths':{p:{m:{'summary':'提要','description':'说明','extra':[1,2]}
                                for m in ('get','post','patch','put','delete','options','head','parameters')}
                             for p in paths}}
        def replay(module,fail):
            app=FastAPI()
            module.install(app)
            endpoint=next(r.endpoint for r in app.routes if r.path.endswith('/inventory'))
            with patch.object(app,'openapi',return_value=schema()),patch.object(module,'market_schema',
                    side_effect=OSError('offline') if fail else None,return_value=schema()):
                return endpoint()
        for fail in (False,True):
            self.assertEqual(replay(old,fail),replay(api_management,fail))

    def test_operator_and_versioned_token_tables_keep_their_wire_shapes(self):
        import os
        from fastapi import HTTPException
        old_api=importlib.import_module(legacy().__package__+'.api_management')
        old_scan=importlib.import_module(legacy().__package__+'.scan_api')
        def run(operator_module,scanner_module,directory):
            path=Path(directory)/'market.db'
            with patch.dict(os.environ,DB_PATH=str(path)):
                app=FastAPI()
                operator_module.install(app)
                operator={r.endpoint.__name__:r.endpoint for r in app.routes if '/api-management/tokens' in r.path}
                @contextmanager
                def connect():
                    with closing(sqlite3.connect(path)) as db,db:
                        db.row_factory=sqlite3.Row
                        yield db
                service=SimpleNamespace(db=connect)
                versioned=FastAPI()
                scanner_module.install(versioned,service)
                agent={r.endpoint.__name__:r.endpoint for r in versioned.routes if r.path.startswith('/api/v1/tokens')}
                def observe(fn,*args):
                    try:return fn(*args)
                    except HTTPException as exc:return exc.status_code,exc.detail
                    except ValueError as exc:return type(exc).__name__,str(exc)
                out=[observe(operator['tokens']),path.exists()]
                with connect() as db:
                    db.execute('CREATE TABLE scan_tokens(id TEXT PRIMARY KEY,digest,name,scopes,created,revoked)')
                    db.executemany('INSERT INTO scan_tokens VALUES (?,?,?,?,?,0)',[
                        ('a','first','<a>','["read"]',7),('b','second','b','["tokens","manage"]',12)])
                out.extend([operator['tokens'](),agent['tokens'](),observe(operator['revoke'],'missing'),
                            agent['revoke']('missing'),operator['revoke']('a'),operator['revoke']('a'),agent['tokens']()])
                with connect() as db:
                    db.execute('UPDATE scan_tokens SET scopes=? WHERE id=?',('["review:read"]'.encode('utf-16'),'a'))
                out.extend([operator['tokens'](),agent['tokens']()])
                with connect() as db:db.execute("UPDATE scan_tokens SET scopes='{'")
                out.append(observe(operator['tokens']))
                return out
        with tempfile.TemporaryDirectory() as a,tempfile.TemporaryDirectory() as b:
            self.assertEqual(run(old_api,old_scan,a),run(api_management,scan_api,b))
