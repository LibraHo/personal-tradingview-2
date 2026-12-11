"""Replay user-confirmed orders against an in-memory broker and disposable journals."""
import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from app import trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


@unittest.skipUnless(trading._native_commit and trading._native_reconcile, 'requires Rust order dispatch')
class OrderCommitParity(unittest.TestCase):
    def test_broker_calls_journal_retry_and_reconciliation(self):
        order_id = '900000000000000001'
        op_id = 'a' * 32
        account = '123456789123456789'
        order = dict(acc_id=account, env='SIMULATE', code='US.SNDK', qty=2, price=100,
                     order_type='NORMAL', side='BUY', session='RTH', time_in_force='DAY')
        old_order = dict(code=order['code'], qty=5, dealt_qty=0, price=100, order_id=order_id,
                         trd_side='BUY', order_type='NORMAL', order_status='SUBMITTED', session='RTH')
        def replay(module, path, action, case):
            broker = FakeBroker()
            engine = module.TradeEngine(path, broker)
            now = [1700000000.]
            arm = {'expires': now[0] + 5}
            sent = []
            if action != 'PLACE':
                broker.rows = [old_order.copy()]
            for name in ('place', 'modify'):
                method = getattr(broker, name)
                def capture(*args, name=name, method=method):
                    sent.append((name,copy.deepcopy(args)))
                    if case == 'reject':
                        raise module.BrokerRejected('测试拒绝')
                    value = method(*args)
                    if case in ('uncertain','manual','mismatch','other-first'):
                        raise module.BrokerUncertain('模拟失去回执')
                    if case == 'timeout':
                        raise TimeoutError('simulated timeout')
                    if case == 'interrupt':
                        raise KeyboardInterrupt()
                    return value
                setattr(broker, name, capture)
            with patch('time.time', side_effect=lambda:now[0]), patch('secrets.token_urlsafe',return_value='preview'):
                item = engine.preview('owner', {**order,'action':action,'order_id':order_id})
                def rate():
                    if case == 'arm-during-rate':
                        arm['cancelled'] = True
                engine.rate = rate
                if case == 'expires':
                    now[0] += 20
                if case == 'cancel-arm':
                    arm['cancelled'] = True
                if case == 'arm-expires':
                    arm['expires'] = now[0]
                if case == 'insufficient':
                    broker.cash_qty = 0
                if case == 'changed':
                    broker.rows[0] = {**broker.rows[0], 'price':99}
                if case == 'expires-during-check':
                    original_authorize=engine.authorize
                    def slow(*args):
                        original_authorize(*args)
                        now[0]+=11
                    engine.authorize=slow
                key = 'broken' if case=='bad-id' else op_id
                owner = 'other' if case=='wrong-owner' else 'owner'
                def call(fn,*args):
                    try:
                        return copy.deepcopy(fn(*args))
                    except (Exception,KeyboardInterrupt) as exc:
                        return type(exc).__name__,str(exc)
                fn = lambda: engine.commit(owner,item['preview_id'],key,arm)
                first = call(fn)
                before = copy.deepcopy(engine.operation(key))
                retry = call(fn)
                if case == 'interrupt':
                    engine = module.TradeEngine(path,broker)
                if case == 'mismatch':
                    if action=='PLACE':
                        broker.rows[-1]['remark']='another'
                    elif action=='MODIFY':
                        broker.rows[-1]['qty']+=1
                    else:
                        broker.rows[-1]['order_status']='SUBMITTED'
                if case=='other-first':
                    # The first matching order id wins even if the next has the requested state.
                    duplicate=broker.rows[-1].copy()
                    duplicate.update(qty=0,order_status='SUBMITTED',remark='unrelated')
                    broker.rows.insert(0,duplicate)
                if case=='manual':
                    now[0]+=61
                    reviewed=call(engine.acknowledge_unknown,key,'已在券商核对 '+key)
                else:
                    reviewed=None
                reconciled=call(engine.reconcile,key)
                wrong_session=call(engine.commit,'other-after-retry','missing',key)
                return (first,before,retry,reviewed,reconciled,wrong_session,sent,engine.previews,
                        engine.journal(account,'SIMULATE'))
        count=0
        with tempfile.TemporaryDirectory() as directory:
            for action in ('PLACE','MODIFY','CANCEL'):
                cases=['accept','reject','uncertain','timeout','interrupt','manual','mismatch',
                       'other-first','expires','expires-during-check','cancel-arm','arm-expires',
                       'arm-during-rate','bad-id','wrong-owner']
                if action!='CANCEL':
                    cases.append('insufficient')
                if action!='PLACE':
                    cases.append('changed')
                for case in cases:
                    with self.subTest(action=action,case=case):
                        prefix=Path(directory)/f'{action}-{case}'
                        with patch.multiple(trading,_native_commit=None,_native_reconcile=None):
                            prior=replay(legacy(),str(prefix)+'-v1',action,case)
                        actual=replay(trading,str(prefix)+'-v2',action,case)
                        self.assertEqual(actual,prior)
                        self.assertEqual(len(actual[6]),int(case in cases[:8]))
                        count+=1
        self.assertEqual(count,49)

    def test_live_adapter_row_cannot_change_the_preview_snapshot(self):
        with tempfile.TemporaryDirectory() as root:
            broker=FakeBroker()
            engine=trading.TradeEngine(Path(root)/'journal',broker)
            row=dict(order_id='900000000000000001',code='US.SNDK',qty=5,dealt_qty=0,
                     price=100,trd_side='BUY',order_type='NORMAL',order_status='SUBMITTED',session='RTH')
            broker.rows=[row]
            preview=engine.preview('owner',dict(acc_id='123456789123456789',env='SIMULATE',
                                   action='CANCEL',order_id=row['order_id']))
            row['price']=99
            with self.assertRaisesRegex(trading.TradeError,'订单已被修改'):
                engine.commit('owner',preview['preview_id'],'a'*32)
            self.assertEqual(broker.calls,[])
