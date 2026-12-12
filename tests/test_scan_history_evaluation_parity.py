"""Replay checkpoint recovery, cross-period expiry and demand paging against V1."""
import asyncio
from contextlib import ExitStack
import importlib
import json
import sqlite3
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_service
from test_order_preview_parity import legacy


def run(module, plan_matches, checkpoint, backfill, behavior):
    service = object.__new__(module.ScanService)
    plan = {'id':'p','version':7,'rules':[{'period':'1d'}, {'period':'5m'},{}], 'lookback':2}
    monitor = {'id':'m','activated_at':15,'backfill':backfill}
    events = []
    calls = 0

    class Rows(list):
        mode = 'extended'
        session_end = 300
        valid_until = 105
        def check(self):
            events.append(('check',self[0]['time']))
        async def older(self, needed):
            events.append(('older', needed))
            if behavior == 'boundary':
                return False
            self.insert(0,{'time':3})
            return True

    rows = {p:Rows([{'time':20}]) for p in ('1d','5m')}
    if behavior in ('refresh','still_expired','load_error'):
        rows['5m'].valid_until = 99

    async def load(symbol, period, **options):
        events.append(('load',symbol,period,options))
        if behavior == 'load_error':
            raise ValueError('模拟行情中断')
        replacement = Rows([{'time':20}])
        replacement.valid_until = 99 if behavior=='still_expired' else 111
        return replacement

    def evaluate(data, requested, period, limit, *, strict, since):
        nonlocal calls
        calls += 1
        events.append(('evaluate',requested.copy(),period,limit,strict,since))
        if behavior == 'more' and calls == 1:
            raise module.HistoryShortage('1d',5,1)
        return [{'time':data[period][0]['time']}]

    service.load = load
    service.feed_identity = lambda: 'feed'
    with sqlite3.connect(':memory:') as db, ExitStack() as stack:
        db.execute('CREATE TABLE scan_checkpoints (monitor_id,symbol,period,payload)')
        state={'plan_id':'p','plan_version':7,'market_feed':'feed' if plan_matches else 'previous','time':checkpoint}
        db.execute('INSERT INTO scan_checkpoints VALUES(?,?,?,?)',('m','US.SPY','5m',json.dumps(state)))
        service.db = lambda:db
        for key,value in [('ScanBars',Rows),('evaluate',evaluate),('time',SimpleNamespace(time=lambda:100))]:
            stack.enter_context(patch.object(module,key,value))
        try:
            result=asyncio.run(service.evaluate_history(rows,plan,'5m',monitor,'US.SPY'))
        except Exception as exc:
            result=type(exc).__name__,str(exc),type(exc.__cause__).__name__
        return result,events,dict(rows)


class ScanHistoryEvaluationParity(unittest.TestCase):
    def test_checkpoint_scope_multi_period_refresh_and_history_boundary(self):
        original=importlib.import_module(legacy().__package__+'.scan_service')
        for valid in (True,False):
            for checkpoint in (0,12,20):
                for backfill in (True,False):
                    for action in ('cached','more','refresh','still_expired','load_error','boundary'):
                        with self.subTest(valid=valid,checkpoint=checkpoint,backfill=backfill,action=action):
                            self.assertEqual(run(original,valid,checkpoint,backfill,action),
                                             run(scan_service,valid,checkpoint,backfill,action))
