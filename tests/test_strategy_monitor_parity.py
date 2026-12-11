"""Replay the TLS gateway's poll callback with a fake clock and in-memory broker."""
from contextlib import ExitStack
from copy import deepcopy
import importlib.util
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from fastapi import FastAPI, HTTPException
from app import strategy_api


def replay_factory(module):
    trace = []
    cases = {}
    items = []
    current = {}
    store = Mock()
    clock = lambda: 9000
    store.list.side_effect = lambda: list(items)

    def get(sid):
        trace.append(('get', sid))
        return current[sid]

    def event(*args):
        trace.append(('event', deepcopy(args)))
        current[args[0]]['status'] = args[2]

    def claim(sid, stamp, missed, revision):
        trace.append(('claim', sid, stamp, missed, revision))
        return not cases[sid].get('claimed')

    def revoke(sid):
        trace.append(('revoke', sid))
        store.arms.pop(sid, None)

    def disarm(sid):
        revoke(sid)
        event(sid, 'DISARMED', '自动执行已关闭，继续仅监控')

    def valid(owner, at):
        trace.append(('valid', owner, at))
        return owner != 'logged-out'

    def get_session(owner):
        return {'expires': 9100} if valid(owner, clock()) else None

    async def evaluate(cfg, lease):
        sid = cfg['id']
        case = cases[sid]
        trace.append(('evaluate', sid, lease))
        if case.get('changed'):
            current[sid]['revision'] += 1
        if case.get('paused'):
            current[sid]['enabled'] = False
        if case.get('failure') == 'evaluate':
            raise ValueError('无可用收线')
        return dict(stale=case.get('stale'), bar_time=case.get('stamp', 8600), bar_end=case.get('end', 9000),
                    buy=case.get('buy', True), sell=case.get('sell', False))

    async def rpc(method, owner, cfg, side, result, arm):
        case = cases[cfg['id']]
        trace.append(('rpc', method, owner, cfg['id'], side, arm['executions'], result['bar_time']))
        if case.get('failure') == 'rpc':
            raise HTTPException(400, '限额不足')
        if case.get('failure') == 'disconnect':
            raise OSError('fixture disconnected')
        return dict(state=case.get('receipt', 'ACCEPTED'), id='000009007199254740993')

    store.get.side_effect = get
    store.claim.side_effect = claim
    store.event.side_effect = event
    store.revoke.side_effect = revoke
    store.disarm.side_effect = disarm
    app = FastAPI()
    stack = ExitStack()
    stack.enter_context(patch.object(module, 'StrategyStore', return_value=store))
    stack.enter_context(patch.object(module, 'market_evaluate', evaluate))
    stack.enter_context(patch.object(module, 'time', SimpleNamespace(time=clock)))
    module.register_strategy_api(app, Path('/unused'), SimpleNamespace(valid=valid, get=get_session), rpc)

    async def run(case):
        cases.clear()
        cases.update(primary=case, second={'buy': False})
        items.clear()
        current.clear()
        store.arms = {}
        for sid, value in cases.items():
            row = dict(id=sid, revision=7, enabled=value.get('enabled', True), last_bar=8540,
                       config=dict(id=sid, period='1m', execution=dict(max_executions=2)),
                       status=value.get('status', '监控中'))
            items.append(deepcopy(row))
            current[sid] = row
            if value.get('armed', True):
                store.arms[sid] = dict(owner=value.get('owner','fixture-owner'), expires=value.get('expires',9100),
                                       executions=value.get('executions', 0))
        trace.clear()
        await app.state.strategy_poll_once()
        return deepcopy((trace, store.arms, current))
    return stack, run


class StrategyMonitorTests(unittest.IsolatedAsyncioTestCase):
    async def test_old_and_new_poll_order_and_receipts(self):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen strategy API')
        spec = importlib.util.spec_from_file_location('app._reference_strategy_api', Path(root, 'app/strategy_api.py'))
        prior = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(prior)
        with ExitStack() as stack:
            old_stack, old = replay_factory(prior)
            stack.enter_context(old_stack)
            new_stack, new = replay_factory(strategy_api)
            stack.enter_context(new_stack)
            cases = [dict(enabled=False), dict(changed=True), dict(paused=True), dict(stale=True),
                     dict(stale=True, status='行情过期，暂停信号执行'), dict(owner='logged-out'), dict(claimed=True)]
            cases.extend(dict(stamp=stamp, end=end) for stamp in (8540, 8600, 8630, 8631) for end in (8909, 8910, 9000))
            cases.extend(dict(buy=buy, sell=sell, armed=armed) for buy in (True, False)
                         for sell in (True, False) for armed in (True, False))
            cases.extend(dict(executions=n, expires=t, receipt=s) for n in (0, 1, 2) for t in (8999, 9000, 9100)
                         for s in ('ACCEPTED','REJECTED','UNKNOWN','SENDING','vendor-state'))
            cases.extend(dict(failure=k) for k in ('evaluate','rpc','disconnect'))
            for case in cases:
                self.assertEqual(await new(case), await old(case), case)
            events, arms, state = await new({})
            self.assertLess(next(i for i,e in enumerate(events) if e[0]=='claim'),
                            next(i for i,e in enumerate(events) if e[0]=='rpc'))
            self.assertEqual(arms['primary']['executions'],1)
