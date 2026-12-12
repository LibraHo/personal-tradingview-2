"""Compare manual fills, position imports and plan fingerprints before any writes."""
from contextlib import closing
import importlib
import sqlite3
import uuid
from unittest.mock import patch
import unittest

from app import ledger
from test_order_preview_parity import legacy


class LedgerInputParity(unittest.TestCase):
    def test_symbol_contract_rows_and_original_request_fingerprints(self):
        original = importlib.import_module(legacy().__package__ + '.ledger')

        def replay(module):
            observed = []
            def record(method,*args):
                with closing(sqlite3.connect(':memory:')) as db, db:
                    db.row_factory=sqlite3.Row
                    module.schema(db)
                    try:
                        with patch.object(module.uuid,'uuid4',return_value=uuid.UUID(int=5)), \
                             patch.object(module,'now',return_value='2026-10-16T12:00:00+00:00'):
                            result=method(db,*args)
                        tables=['ledger_requests','ledger_snapshot_receipts','ledger_positions']
                        persisted=[[tuple(row) for row in db.execute('SELECT * FROM '+table)] for table in tables]
                        observed.append((result,module.digest(result),persisted))
                    except Exception as error:
                        if not hasattr(error,'status_code'):
                            raise
                        observed.append((type(error).__name__,error.status_code,str(error)))
            date='2026-10-16'
            fields=dict(symbol='US.SPY',kind='option',code='US.SPY261016C500000',expiry=date,
                        strike=500,right='C',qty=1,price=3.5,account='sample',request_id='test',
                        side='BUY',at='2026-10-15T18:00:01.12345+03:00',manual_confirm=True)
            for code,changes in [
                ('US.SPY261016C500000',{}), ('US.SPY1261016C500000',{}),
                ('US.SPY1261016C５０００００',{}), ('US.SPY261016C٥٠٠٠٠٠',{}),
                ('US.SPY261016C50000²',{}), ('US.SPY２６１０１６C500000',{}),
                ('US.SPY261016C0500000',{}), ('US.SPY261016C500000',{'right':'P'}),
                ('US.SPY261016C00000500000',{}), ('US.SPY261016C500000',{'strike':499}),
                ('US.SPY261016C500000',{'manual_confirm':False}),
                ('US.SPY',{'kind':'stock'}), ('US.SPY',dict(kind='stock',expiry=None,strike=None,right=None)),
                ('SH.10000001',dict(symbol='SH.600000')), ('BJ.10000001',dict(symbol='BJ.430047'))]:
                body=module.Fill(**{**fields,**changes,'code':code})
                record(module.save_manual,'US' if body.symbol.startswith('US.') else 'CN',body)
            for data in ([],[{'symbol':'BJ.430047','code':'BJ.430047','kind':'stock','qty':-3}],
                         [{'symbol':'SZ.000001','code':'SZ.000001','kind':'stock','qty':2}]*2):
                record(module.save_snapshot,'CN',module.Snapshot(account='A',as_of=fields['at'],complete=True,rows=data),'manual')
            for market,symbol in (('US','US.BRK.B'),('US','US.S261016P1'),('US','US.A-B'),('US','US.1'),
                                  ('CN','BJ.430047'),('CN','BJ.４３００４７'),('CN','US.SPY')):
                for details in ({},{'details':None},{'details':{}},{'details':{'strategy':'indicator','risk':{'defense_reference':None}}},
                                {'details':{'strategy':'limit_up','tracking_period':None}}):
                    body=module.NewPlan(request_id='æ',symbol=symbol,period='1d',trigger='old',side='BUY',**details)
                    record(module.save_plan,market,None,body)
            return observed
        expected=replay(original)
        self.assertEqual(len(expected),53)
        self.assertEqual(replay(ledger),expected)

    def test_indicator_validation_order_and_original_types(self):
        original = importlib.import_module(legacy().__package__ + '.ledger')
        def replay(module):
            checked=[]
            def validate(cls, data):
                try:
                    checked.append(('ok',cls.model_validate(data).model_dump_json()))
                except ValueError as err:
                    checked.append(('error',[(e['type'],e['loc'],e['msg']) for e in err.errors()]))
            pairs=(('SIXPULSE','reds'),('BOLL','above'),('SMA','above'),('EMA','below'),
                   ('BBI','above'),('VWAP','below'),('MACD','bearish'),('RSI','above'),('PRICE','above'))
            anchors=dict(time1=1,time2=8640000000000,price1=1,price2=2**1023)
            base=dict(id='cond',source='TREND',signal='above',period='1d')
            for values in (anchors,{**anchors,'price2':2**1024},{**anchors,'time1':True},{**anchors,'price1':float('nan')},
                           {**anchors,'time2':0},{**anchors,'time1':2.0},{**anchors,'time2':8640000000001},
                           {**anchors,'time1':anchors['time2']},{**anchors,'time3':3}):
                validate(module.PlanCondition,{**base,'params':values})
            for src,signal in pairs:
                cond={**base,'source':src,'signal':signal,'line':'mid' if src=='BOLL' else 'main'}
                for threshold in (0,.5,1,6,7,99,100):
                    validate(module.PlanCondition,{**cond,'threshold':threshold})
                for params in ({},{'bad':1},{'fast':5.0,'slow':6},{'fast':26},{'period':True},{'period':2000},
                               {'period':2001},{'periods':[2,3]},{'periods':[2.,3]}, {'periods':[0]},
                               {'periods':list(range(1,14))},{'reset':'weekly'},{'reset':'never'},
                               {'stddev':.25},{'stddev':float('inf')},{'rsiFast':15},{'mtmSlow':3}):
                    validate(module.PlanCondition,{**cond,'params':params})
                validate(module.PlanCondition,{**cond,'signal':'greens','params':{'bad':1},'threshold':0})
            item={**base,'source':'PRICE','threshold':10}
            for strategy in ('limit_up','indicator','news','other'):
                for entry,exit in (([],[]),([item],[]),([],[item]),([item],[item])):
                    validate(module.PlanDetails,dict(strategy=strategy,entry={'items':entry},exit={'items':exit}))
                validate(module.PlanDetails,dict(strategy=strategy,risk={'defense_reference':{'period':'1d','label':'manual'}}))
            for lo,hi in ((None,None),(2,1),(4,4),(3,3.1)):
                validate(module.PlanLevels,{'platform_low':lo,'platform_high':hi})
            return checked
        self.assertEqual(replay(ledger),replay(original))
