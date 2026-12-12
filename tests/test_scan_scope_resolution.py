"""Compare the complete scanner target list, lookup batches and frozen boards with V1."""
import ast
import asyncio
import copy
import json
import os
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from app import scan_service


class ResolutionParity(unittest.TestCase):
    def test_provider_calls_and_targets_match_frozen_service(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:self.skipTest('requires frozen scanner')
        source=Path(root)/'app/scan_service.py'
        tree=ast.parse(source.read_text())
        cls=next(c for c in tree.body if isinstance(c,ast.ClassDef) and c.name=='ScanService')
        cls.body=[f for f in cls.body if getattr(f,'name',None) in ('watchlists','resolve')]
        tree.body=[cls]
        calls=[]
        provider_map={}
        def read(scope,codes):
            calls.append(('names',scope,list(codes)))
            return {c:('查到 '+c if not c.endswith('3') else '') for c in codes}
        def select(feed,market,cap):
            calls.append(('route',market,cap))
            source=provider_map.get((market,cap),'opend')
            return SimpleNamespace(provider=SimpleNamespace(source_id=source,names=lambda codes:read(market,codes)))
        def save(db,source,feature,names):calls.append(('save',source,feature,dict(names)))
        bindings=dict(asyncio=asyncio,json=json,SYMBOL=scan_service.SYMBOL,select_feed=select,
                      save_labels=save,market_of=scan_service.market_of)
        exec(compile(tree,str(source),'exec'),bindings)
        legacy=bindings['ScanService']
        def run(service, path=":memory:"):
            calls.clear()
            db=sqlite3.connect(path,check_same_thread=False)
            db.row_factory=sqlite3.Row
            self.addCleanup(db.close)
            db.executescript('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT); CREATE TABLE symbol_names(symbol TEXT,name TEXT); CREATE TABLE radar_cache(key TEXT,payload TEXT); CREATE TABLE scan_symbol_labels(source TEXT,capability TEXT,symbol TEXT,name TEXT)')
            db.execute('INSERT INTO symbol_names VALUES(?,?)',('US.AAPL','本地名字'))
            db.execute('INSERT INTO radar_cache VALUES(?,?)',('catalog:US:a',json.dumps({'rows':[{'symbol':'US.AAPL','name':'板块名'},{'symbol':'US.BK8','name':'行业'}]})))
            db.execute('INSERT INTO scan_symbol_labels VALUES(?,?,?,?)',('alternate','names','US.NVDA','其他行情源'))
            group=dict(id='radar-favorites',name='关注',symbols=['US.NVDA','US.AAPL','US.X'])
            cn=dict(id='c',name='A股',symbols=['SH.600000','SZ.000001'])
            codes=['US.X'+str(i) for i in range(235)]
            work={'markets':{'CN':{'groups':[cn]},'US':{'groups':[group,dict(id='second',name='同名',symbols=['US.AAPL','US.BK8'])]}}}
            obj=service.__new__(service);obj.db=lambda:db;obj.main=SimpleNamespace(market_data='fixture')
            obj.database_path=lambda:path
            obj.main.connect_db=obj.db
            def members(code):
                calls.append(('members',code))
                return {'stale':code.endswith('99'),'rows':[{'name':'已有名称','symbol':'US.AAPL','weight':12},{'name':'','symbol':'US.X3'}]}
            obj.radar=SimpleNamespace(members=members)
            async def allowed(m):calls.append(('market',m));return m=='US'
            outcomes=[]
            def capture(fn):
                before=len(calls)
                try:answer=('ok',fn())
                except Exception as e:answer=(type(e).__name__,str(e))
                outcomes.append((answer,copy.deepcopy(calls[before:])))
            for payload in ({'groups':[group]},work):
                db.execute('INSERT OR REPLACE INTO settings VALUES(?,?)',('workspace',json.dumps(payload)))
                db.commit()
                for m in (None,'US','CN','HK'):capture(lambda:obj.watchlists(m))
                for scope,snap,frozen,available,cached in [
                    ({'kind':'all'},None,None,None,False),({'kind':'favorites','market':'US'},None,None,None,False),
                    ({'kind':'groups','groups':['CN:c']},None,None,None,True),
                    ({'kind':'groups','groups':['missing']},None,None,allowed,False),
                    ({'kind':'symbols','symbols':codes+['SH.600000','US.AAPL']},None,None,None,False),
                    ({'kind':'all'},{'selected_groups':[cn]},None,None,False),
                    ({'kind':'members','symbols':['US.BK8','SH.BK8','US.BK8']},None,{},allowed,False),
                    ({'kind':'members','symbols':['US.BK8','US.BK99']},None,{},None,False),
                    ({'kind':'symbols','symbols':['US.long-invalid']},None,None,None,False),
                    ({'kind':'members','market':'CN','symbols':['US.BK8']},None,None,None,False),
                    ({'kind':'symbols','market':'US','symbols':['SZ.000001']},None,None,None,False),
                    ({'kind':'symbols','symbols':[]},None,None,None,False),({'kind':'other'},None,None,None,True)]:
                    capture(lambda:asyncio.run(obj.resolve(scope,cached,snap,available,frozen)))
                    outcomes.append(copy.deepcopy(frozen))
            return outcomes
        provider_map['US','names']='alternate'
        with patch.object(scan_service,'select_feed',select),patch.object(scan_service,'save_labels',save):
            expected=run(legacy);actual=run(scan_service.ScanService)
            with tempfile.TemporaryDirectory() as folder:
                persisted=run(scan_service.ScanService,Path(folder)/"scopes.db")
        self.assertEqual(expected,persisted)
        self.assertEqual(expected,actual)
        outcomes = [item for item in actual if isinstance(item, tuple)]
        expanded = next((answer, events) for answer, events in outcomes
                        if answer[0] == 'ok' and isinstance(answer[1], list) and len(answer[1]) == 237)
        rows, events = expanded[0][1], expanded[1]
        self.assertEqual([row['symbol'] for row in rows[-2:]], ['SH.600000', 'US.AAPL'])
        self.assertEqual([len(call[2]) for call in events if call[:2] == ('names','US')], [100,100,35])
        self.assertTrue(any(event[0] == 'save' for event in events))
        self.assertTrue(any(isinstance(item, dict) and list(item) == ['US.BK8'] for item in actual))
        self.assertIn(('ValueError','板块成分目录过期'), [answer for answer, _ in outcomes])
