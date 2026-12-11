"""Replay version changes, confirmation delays and restart/retry decisions through Tracker.check."""
import asyncio
from contextlib import closing, contextmanager
from datetime import date, datetime, timezone
import importlib
import json
import sqlite3
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from app import plan_tracking
from test_order_preview_parity import legacy


class PlanScheduleParity(unittest.TestCase):
    def replay(self, module, path, market):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db, db:
                db.row_factory = sqlite3.Row
                yield db

        day = '2026-11-19'
        today = date.fromisoformat(day)
        stamp = lambda t: datetime.fromtimestamp(t,timezone.utc).isoformat()
        start = int(datetime.fromisoformat(day+'T13:00:00+00:00').timestamp())
        periods = ['1m','1m',None,'1d','1w','1mo']
        versions = [dict(updated_at=stamp(start + delta), revision=i+1, status='closed' if p is None else 'active',
                         details={'tracking_period':p,'risk':{'defense_reference':{'period':'5m'}}}) for
                    i,(p,delta) in enumerate(zip(periods,[-100,60,120,180,300,360]))]
        plan = dict(history=versions,revision=6,id='scheduled')
        calendar = {day:'WHOLE','2026-11-20':'MORNING','2026-11-21':'CLOSED','2026-11-23':'WHOLE'}
        all_slots = [(start+offset-60,start+offset,day) for offset in range(0,481,60)]
        def grid(period):
            return [(start-86400,start-86400+1,'2026-09-30'),*all_slots]
        def observe(market,version,slot,period,series,ref,previous):
            return dict(day=slot[2],close_time=slot[1],period=period,version=version['revision'],previous=previous,
                        error=None if period=='1m' and version['revision']==2 else 'missing history')
        results = []
        with connect() as db:
            module.ledger.schema(db)
            db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',(market,plan['id'],'symbol',6,stamp(start),'{}'))
        for advance in [4.99,5,64.99,65,125,185,245,305,365,425,485,600,100000]:
            now = start+advance
            for state in [None, (0,1), (int(now)+1,2), (int(now),0), (int(now)-300,3)]:
                with connect() as db:
                    db.execute('DELETE FROM ledger_plan_bars')
                    if state:
                        for (a,e,d) in all_slots[::2]:
                            db.execute('INSERT INTO ledger_plan_bars VALUES(?,?,?,?,?,?)',
                                       (market,plan['id'],e,d,state[0],json.dumps({'attempts':state[1]})))
                calls = []
                async def feed(period,mode,*,retry=False):
                    calls.append(('feed',period,mode,retry))
                def persist(_connect,_market,_plan,rows,_calendar,_now):
                    calls.append(('rows',rows))
                worker=module.Tracker(connect,None,None)
                with patch.object(module,'observe',observe),patch.object(module,'persist',persist),patch.object(module.ledger,'now',return_value=stamp(now)):
                    asyncio.run(worker.check(plan,market,today,now,calendar,grid,feed))
                with connect() as db:
                    status=db.execute('SELECT * FROM ledger_plan_daily_status ORDER BY id').fetchall()
                results.append((calls,worker.next_check,tuple(map(tuple,status))))
        return results

    def test_closed_slots_and_next_attempts(self):
        v1 = importlib.import_module(legacy().__package__+'.plan_tracking')
        with tempfile.TemporaryDirectory() as tmp:
            for market in ['US','CN']:
                expected=self.replay(v1,Path(tmp)/('old'+market),market)
                actual=self.replay(plan_tracking,Path(tmp)/('new'+market),market)
                for i,(a,b) in enumerate(zip(expected,actual,strict=True)):
                    with self.subTest(market=market, step=i):
                        self.assertEqual(a,b)
