"""Exercise both import routes with frozen V1 handlers and local provider fixtures."""
import ast
import asyncio
from contextlib import contextmanager
import copy
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from fastapi import HTTPException

from app import main


class WatchlistRoutingTests(unittest.TestCase):
    def test_provider_grouping_legacy_workspaces_and_transaction_rollback(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen watchlist loader')
        source=Path(root)/'app/main.py'
        tree=ast.parse(source.read_text())
        tree.body=[node for node in tree.body if getattr(node,'name',None) in ('merge_watchlists','import_watchlists')]
        for node in tree.body:
            node.decorator_list=[]
        calls=[]
        providers={}
        routes={}
        def route(market,feature):
            calls.append((market,feature))
            source=routes[market]
            def read():
                calls.append(('fetch',source))
                result=providers[source]
                if isinstance(result,Exception): raise result
                return copy.deepcopy(result)
            return SimpleNamespace(provider=SimpleNamespace(source_id=source),feature=lambda name:read)
        adapter=SimpleNamespace(for_market=route)
        scope=dict(os=os,hashlib=hashlib,json=json,asyncio=asyncio,SYMBOL_RE=main.SYMBOL_RE,
                   connect_db=main.connect_db,market_data=adapter,HTTPException=HTTPException)
        exec(compile(tree,str(source),'exec'),scope)
        title='美股🙂同名分组'*4
        remote=[dict(name=title,kind='CUSTOM',symbols=['US.X','US.X','US.BRK.B','SH.600519','SZ.BK2','HK.123','']),
                dict(name='🌱',kind='AUTO',symbols=['SZ.000001','US.BRK.B']),
                dict(name=title,kind='CUSTOM',symbols=['US.NVDA','US.NVDA','SZ.LIST9'])]
        def replay(path,load):
            with patch.object(main,'DB',str(path)),patch.object(main,'market_data',adapter):
                with main.connect_db() as db:
                    db.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)')
                    db.execute('INSERT INTO settings VALUES(?,?)',('drawing_revision','491'))
                out=[]
                for initial in [None,{'groups':[{'name':title[:24],'id':'local','symbols':[]},None],'other':2**130},
                                {'activeMarket':'CN','markets':{'US':0,'CN':{'groups':'legacy'}},'fields':{'extra':'保持'}}]:
                    with main.connect_db() as db:
                        db.execute("DELETE FROM settings WHERE key='workspace'")
                        if initial is not None:db.execute('INSERT INTO settings VALUES(?,?)',('workspace',json.dumps(initial)))
                    for selection,split,result in [(None,False,remote),('US',True,remote),('CN',True,[]),
                            (None,True,remote[:1]),('US',True,[dict(kind='CUSTOM',name=title,symbols=[])]),
                            (None,True,RuntimeError('read failed')),(None,True,{}),('CN',True,[{'symbols':[]}]),
                            ('CN',True,[dict(kind='x',name='bad',symbols=[1])]),('UK',True,[])]:
                        routes.update(US='alpaca' if split else 'opend',CN='opend')
                        providers.update(alpaca=remote,opend=result)
                        calls.clear()
                        try: result=asyncio.run(load(selection))
                        except HTTPException as exc: result=(exc.status_code,exc.detail)
                        with main.connect_db() as db:
                            saved=[tuple(x) for x in db.execute('SELECT * FROM settings ORDER BY key')]
                        out.append((json.dumps(result,ensure_ascii=False),list(calls),saved))
                with main.connect_db() as db:
                    db.execute("UPDATE settings SET value=? WHERE key='workspace'",(json.dumps({'old':'界'*100010}),))
                providers.update(opend=remote)
                try:asyncio.run(load('CN'))
                except HTTPException as exc:out.append((exc.status_code,exc.detail))
                with main.connect_db() as db:out.append(db.execute("SELECT value FROM settings WHERE key='workspace'").fetchone()[0])
                return out
        with tempfile.TemporaryDirectory() as directory:
            expected=replay(Path(directory)/'old',scope['import_watchlists'])
            actual=replay(Path(directory)/'new',main.import_watchlists)
        self.assertEqual(actual,expected)
        self.assertEqual(actual[-2][0],413)
