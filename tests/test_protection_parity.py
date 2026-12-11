"""Replay post-fill stops through the public engine with disposable broker journals."""
from contextlib import ExitStack
import copy
from decimal import Decimal
import importlib
import itertools
from pathlib import Path
import tempfile
import unittest
import uuid
from unittest.mock import patch

from app import protection, trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


class ProtectionParity(unittest.TestCase):
    def test_decimal_plans_and_downward_rounding(self):
        prior = importlib.import_module(legacy().__package__+'.protection')
        config=dict(name='  标准  ',mode='STOP_LIMIT',percent=2.5,tolerance=.2)
        def capture(fn,*args):
            try:
                return repr(fn(*args))
            except Exception as exc:
                return type(exc).__name__,str(exc)
        for key in ('name','mode','percent','tolerance','trigger_price'):
            for v in (None,'','保'*41,10,1.0001,'.00001',True,[],Decimal('100.00000000000000000001'),'NaN','0E-1500'):
                args=({**config,key:v},)
                self.assertEqual(capture(prior.stop_config,*args),capture(protection.stop_config,*args),(key,v))
        for basis,percent,option,trigger in itertools.product((100,.37,.0001,'123.45000000000000000001',0),
                  (2.5,99.99,10,0), (True,False), (None,.99,1.01)):
            args=(basis, {**config,'percent':percent,'option':option,'trigger_price':trigger})
            self.assertEqual(capture(prior.stop_prices,*args),capture(protection.stop_prices,*args),args)

    def test_partial_fills_pending_recovery_and_broker_calls(self):
        acc='987654321987654321'
        owner='fixture-owner'
        config=dict(name='示例',mode='STOP_LIMIT',percent=2.5,tolerance=.2)
        action=dict(acc_id=acc,env='REAL',code='US.SNDK',side='BUY',order_type='NORMAL',qty=10,
                    price=100,session='RTH',time_in_force='DAY',protection=config)
        parent_id='1'*32
        uuid1=uuid.UUID(int=1)
        def run(module,path,scenario):
            broker=FakeBroker()
            snapshots=[]
            engine=module.TradeEngine(path,broker)
            def record():
                operations=engine.journal(acc,'REAL')
                snapshots.append(copy.deepcopy((engine.protections(),operations,broker.rows,broker.calls)))
            with ExitStack() as ctx:
                ctx.enter_context(patch('time.time',return_value=2000000000))
                ctx.enter_context(patch('time.sleep'))
                ctx.enter_context(patch('time.monotonic',return_value=1000))
                ctx.enter_context(patch('secrets.token_urlsafe',return_value='test-preview'))
                ctx.enter_context(patch('uuid.uuid4',side_effect=(uuid.UUID(int=i) for i in range(1,10))))
                engine.unlock(owner,acc,'fixture-only')
                preview=engine.preview(owner,action)
                engine.commit(owner,preview['preview_id'],parent_id)
                record()
                parent=broker.rows[0]
                parent.update(dealt_qty=4,dealt_avg_price=100,order_status='FILLED_PART')
                if scenario=='missing-parent':
                    broker.rows=[]
                elif scenario=='parent-rejected':
                    with engine.db() as db:
                        db.execute("UPDATE operations SET state='REJECTED' WHERE id=?",(parent_id,))
                elif scenario=='no-average':
                    parent['dealt_avg_price']=0
                elif scenario=='fractional':
                    parent['dealt_qty']=4.5
                elif scenario=='expired':
                    engine.grant['expires']=0
                elif scenario=='unrecognized':
                    parent.update(dealt_qty=0,order_status='UNRECOGNIZED')
                elif scenario=='broker-unknown':
                    broker.fail=True
                elif scenario=='persist-only':
                    def interrupted(*args):
                        raise KeyboardInterrupt()
                    original=engine.preview
                    engine.preview=interrupted
                    with self.assertRaises(KeyboardInterrupt):
                        engine.tick()
                    record()
                    engine.preview=original
                engine.tick()
                record()
                if len(broker.rows)>1:
                    child=broker.rows[1]
                    if scenario in ('SUBMITTING','WAITING_SUBMIT','UNSUBMITTED','CANCELLED_ALL'):
                        child['order_status']=scenario
                    elif scenario=='missing-child':
                        broker.rows.pop(1)
                    elif scenario=='changed-price':
                        child['aux_price']=1
                    elif scenario=='changed-qty':
                        child['qty']=100
                    elif scenario=='broker-unknown':
                        broker.fail=False
                        engine.reconcile(str(uuid1))
                        engine.resume_protection(owner,parent_id)
                    elif scenario=='restart':
                        engine=module.TradeEngine(path,broker)
                        engine.unlock('new-owner',acc,'fixture-only')
                        engine.resume_protection('new-owner',parent_id)
                engine.tick()
                record()
                if scenario=='corrected':
                    parent.update(dealt_qty=3,dealt_avg_price=100)
                else:
                    parent.update(dealt_qty=10,dealt_avg_price=99.4,order_status='FILLED_ALL')
                if scenario=='prior-child-lost' and len(broker.rows)>1:
                    broker.rows.pop(1)
                for _ in range(2):
                    engine.tick()
                    record()
                return snapshots
        cases=('ordinary','persist-only','missing-parent','parent-rejected','no-average','fractional',
               'expired','unrecognized','broker-unknown','SUBMITTING','WAITING_SUBMIT','UNSUBMITTED',
               'CANCELLED_ALL','missing-child','changed-price','changed-qty','restart','corrected','prior-child-lost')
        with tempfile.TemporaryDirectory() as folder:
            for case in cases:
                with self.subTest(case=case):
                    before=run(legacy(),Path(folder)/(case+'-old'),case)
                    after=run(trading,Path(folder)/(case+'-new'),case)
                    self.assertEqual(before,after)
                    if case=='ordinary':
                        plan=after[-1][0][0]
                        self.assertEqual((plan['state'],plan['covered'],len(plan['children'])),('COMPLETE',10,2))
