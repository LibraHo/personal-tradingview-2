from concurrent.futures import ThreadPoolExecutor
import ast
import importlib.util
import json
import math
import os
import re
from pathlib import Path
import tempfile
from threading import Barrier
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from fastapi.responses import JSONResponse
from app import main as market


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeSettingsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        database = patch.object(market, 'DB', str(Path(directory.name)/'settings.db'))
        database.start()
        self.addCleanup(database.stop)
        market.init_db()

    def test_concurrent_initialization_returns_one_persisted_value(self):
        from nasmarket_scan_native import setting
        barrier = Barrier(8)
        def initialize(i):
            barrier.wait(timeout=10)
            return setting(market.DB, 'theme', json.dumps('light' if i % 2 else 'dark'), True)
        with ThreadPoolExecutor(max_workers=8) as pool:
            winners = list(pool.map(initialize, range(8)))
        with market.connect_db() as db:
            saved, = db.execute("SELECT value FROM settings WHERE key='theme'").fetchone()
            self.assertEqual(db.execute('PRAGMA integrity_check').fetchone()[0], 'ok')
        self.assertEqual(winners, [saved]*8)

    def test_templates_round_trip_across_rust_and_python(self):
        template = {'公式': ['区间', None, 2**100]}
        self.assertEqual(market.put_setting('templates', market.Setting(value=template)), {'ok': True})
        with market.connect_db() as db:
            self.assertEqual(json.loads(db.execute("SELECT value FROM settings WHERE key='templates'").fetchone()[0]),template)
            db.execute("UPDATE settings SET value=? WHERE key='templates'", (json.dumps([template]),))
        self.assertEqual(market.get_setting('templates')['value'], [template])

    def test_public_contract_and_storage_match_frozen_handlers(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen settings handlers')
        source=Path(root)/'app/main.py'
        tree=ast.parse(source.read_text())
        tree.body=[node for node in tree.body if isinstance(node,ast.FunctionDef) and node.name in ('get_setting','put_setting')]
        for node in tree.body:
            node.decorator_list=[]
        spec=importlib.util.spec_from_file_location('app._v1_settings_drawing',Path(root)/'app/drawing_api.py')
        drawing=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(drawing)
        scope=dict(re=re,os=os,json=json,math=math,Setting=market.Setting,connect_db=market.connect_db,
                   HTTPException=HTTPException,JSONResponse=JSONResponse,drawing_api=drawing)
        exec(compile(tree,str(source),'exec'),scope)
        base=dict(enabled=True,cached=False,amount=0,qty=0,count=3)
        inputs=[('workspace',{}),('workspace',[]),('templates',{'旧模板':[None,2**99]}),
                ('templates','X'*99998),('templates','X'*99999),('templates','价'*18000),
                ('theme','dark'),('theme','light'),('theme','invalid'),('theme',None)]
        for change in ({},dict(enabled=0),dict(count=1.),dict(amount=1e12),dict(amount=-.01),dict(qty=True),
                       dict(amount=2**2048),dict(amount=float('nan')),dict(count=[]),dict(count=True),dict(count=7),
                       dict(extra='ignored'),dict(amount='3')):
            inputs.append(('depth-US.A',dict(base,**change)))
        for key in ('depth-US.BRK.B','depth-US.'+'Z'*12,'depth-US.'+'Z'*13,'depth-US.2X','depth-US.a',
                    'depth-US.Ｋ','depth-US.A\n','other',''):
            inputs.append((key,base))
        def capture(call):
            try:
                result=call()
                if isinstance(result,JSONResponse):
                    return (result.status_code,dict(result.headers),result.body)
                return ('ok',json.dumps(result,ensure_ascii=False))
            except HTTPException as err:
                return (err.status_code,err.detail)
            except (ValueError,OverflowError,TypeError) as err:
                return (type(err).__name__,str(err))
        def replay(get,put):
            values=[]
            for key,value in inputs:
                req=market.Setting(value=value,initialize=True)
                values.append((capture(lambda:get(key)),capture(lambda:put(key,req)),capture(lambda:get(key)),req.value))
            values.append(capture(lambda:get('workspace',True,0)))
            with market.connect_db() as db:
                values.append([tuple(row) for row in db.execute('SELECT * FROM settings ORDER BY key')])
            return values
        expected=replay(scope['get_setting'],scope['put_setting'])
        with market.connect_db() as db:
            db.execute('DELETE FROM settings')
        self.assertEqual(replay(market.get_setting,market.put_setting),expected)
