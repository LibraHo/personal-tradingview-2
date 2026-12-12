"""Replay both ledger form-generation entry points without sending a network request."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager, ExitStack
import importlib
import itertools
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from fastapi import APIRouter, FastAPI, HTTPException
from fastapi.testclient import TestClient
from app import ledger, plan_autofill
from test_order_preview_parity import legacy


class FormParity(unittest.TestCase):
    def replay(self, module, path):
        form = importlib.import_module(module.__package__+'.plan_autofill')
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path,timeout=10)) as db:
                db.row_factory=sqlite3.Row
                with db: yield db

        app = FastAPI()
        router = APIRouter(prefix='/api/v1/review')
        options = {'read_path':lambda db:path} if module is ledger else {}
        with patch.object(module,'now',return_value='2024-12-01T00:00:00.000000+00:00'):
            module.install(app,router,connect,**options)
        app.include_router(router)
        trace, calls = [], []
        ids = itertools.count(1)
        def sample(chart, period, limit):
            calls.append(('sample',chart.symbol,period,limit))
            return {'period':period,'mode':chart.mode,'stale':period=='1w','issue':'旧缓存' if period=='1w' else None,
                    'bars':[] if period=='1w' else [[1700000000+i,18,21,17,20,100] for i in range(limit)]}
        def agent(url, token, agent_id, facts, blanks):
            calls.append(('agent',agent_id,facts,blanks))
            if facts['symbol']=='US.QQQ':
                raise HTTPException(503,'模拟网关离线')
            return {k:('🙂'*4999 if k=='exit_note' else '测试') for k in blanks}
        with ExitStack() as stack:
            client = stack.enter_context(TestClient(app,raise_server_exceptions=False))
            stack.enter_context(patch.object(form,'sample',side_effect=sample))
            stack.enter_context(patch.object(form,'agent_text',side_effect=agent))
            stack.enter_context(patch.dict(os.environ,OPENCLAW_BASE_URL='',OPENCLAW_GATEWAY_TOKEN='',OPENCLAW_AGENT_ID=''))
            if form is plan_autofill:
                claim=stack.enter_context(patch.object(form,'plan_fill_claim', wraps=form.plan_fill_claim))
                finish=stack.enter_context(patch.object(form,'plan_fill_finish', wraps=form.plan_fill_finish))
                page=stack.enter_context(patch.object(form,'plan_fill_history', wraps=form.plan_fill_history))
            def post(symbol='US.AAPL',side='BUY',details=None,ident=None,status=200,**fields):
                market='US' if symbol.startswith('US.') else 'CN'
                ident=ident or format(next(ids),'032x')
                prefix='/api/v1/review' if int(ident,16)%2 else '/api/review'
                body=dict(symbol=symbol,side=side,period='1d',details=details or {},request_id=ident,**fields)
                response=client.post(prefix+'/ledger/autofill',params={'market':market},json=body)
                self.assertEqual(response.status_code,status,response.text)
                trace.append(response.content)
                return ident
            levels=dict(previous_high=11,platform_high=11,previous_low=9,platform_low=9)
            conditions=[dict(id=str(i),source=src,period='5m',signal=sig,threshold=value,line=line,params=params)
                        for i,(src,sig,value,line,params) in enumerate([
                            ('SIXPULSE','reds',4,'main',{}),('PRICE','below',12.3456789,'main',{}),
                            ('BOLL','above',0,'upper',{}),('MACD','bearish',0,'main',{}),
                            ('RSI','above',39,'main',{}),('SMA','below',0,'main',{}),
                            ('TREND','above',0,'main',dict(time1=1,time2=2,price1=0.00000011,price2=11))])]
            for symbol in ('US.BRK-B','SZ.000001','SH.510300','BJ.123456'):
                for side in ('SELL','BUY'):
                    post(symbol,side,dict(entry={'join':'any','items':conditions},risk={'qty':13.12},levels=levels),last_close=10)
                for strategy in ('limit_up','news','other'):
                    post(symbol,details={'strategy':strategy,'levels':levels},last_close=10.123456789,
                         status=422 if strategy=='limit_up' and symbol.startswith('US.') else 200)
            ident=post(details={'title':'手写','risk':{'entry_price':10,'note':'已有','qty':50},
                               'entry_note':'已写','exit_note':'已写'},size='原仓位',stop=9)
            post(ident=ident,status=409)
            with connect() as db:
                db.execute("INSERT INTO plan_fill_settings VALUES(1,'openclaw','offline','fake','fixture')")
            post('SH.600000',details={'entry':{'items':conditions},'title':'已有'},last_close=12.5)
            post('US.QQQ',status=503)
            post('SH.510300',details={'entry_note':'保留','exit_note':'保留','title':'保留','risk':{'note':'保留'}})
            with connect() as db:
                db.execute("UPDATE plan_fill_settings SET provider='local'")
                db.execute("INSERT INTO plan_fill_runs VALUES('z','CN','SZ.000001','local','2000',NULL,'running','')")
                db.execute("INSERT INTO plan_fill_runs VALUES('w','CN','SZ.000001','local','2999',NULL,'running','')")
            for q in [{'market':'CN'},{'market':'CN','symbol':'SH.600000'},{'market':'US','request_id':ident},
                      {'market':'CN','request_id':ident},{'market':'US','symbol':'US.AAPL','request_id':ident}]:
                response=client.get('/api/v1/review/ledger/autofill/history',params=q)
                self.assertEqual(response.status_code,200,response.text)
                trace.append(response.content)
            with ThreadPoolExecutor(2) as pool:
                payload={'request_id':'f'*32,'symbol':'US.AAPL','side':'BUY','period':'1d','details':{}}
                statuses=sorted(pool.map(lambda _:client.post('/api/review/ledger/autofill?market=US',json=payload).status_code,range(2)))
                self.assertEqual(statuses,[200,409])
            if form is plan_autofill:
                self.assertGreater(claim.call_count,20)
                self.assertGreater(finish.call_count,20)
                self.assertEqual(page.call_count,5)
            with connect() as db:
                trace.append([tuple(row) for row in db.execute('SELECT * FROM plan_fill_runs ORDER BY id')])
                self.assertEqual(db.execute('SELECT COUNT(*) FROM ledger_plans').fetchone()[0],0)
        return trace,calls

    def test_suggestions_coverage_receipts_and_concurrency(self):
        old=importlib.import_module(legacy().__package__+'.ledger')
        with tempfile.TemporaryDirectory() as root:
            expected=self.replay(old,Path(root)/'old.sqlite')
            actual=self.replay(ledger,Path(root)/'new.sqlite')
            # Keep failures readable even when an agent note is thousands of characters long.
            for name, left, right in zip(('responses and receipts','provider calls'), expected, actual):
                self.assertEqual(len(left), len(right), name)
                for index, (before, after) in enumerate(zip(left, right)):
                    with self.subTest(section=name, index=index):
                        self.assertEqual(before, after)

    def test_only_requested_fields_are_returned(self):
        with patch.object(plan_autofill, 'complete', return_value='```JSON\n{"title":"保留原文","risk_note":"核实"}\n```') as complete:
            self.assertEqual(plan_autofill.agent_text('', '', 'default', {}, ['risk_note']), {'risk_note':'核实'})
            self.assertEqual(complete.call_args.args[-1], {'facts':{}, 'blanks':['risk_note']})
            for invalid in ['{}', '错误', '{"title":"无关字段"}']:
                complete.return_value = invalid
                with self.assertRaises(HTTPException) as error:
                    plan_autofill.agent_text('', '', 'default', {}, ['risk_note'])
                self.assertEqual(error.exception.status_code, 502)
