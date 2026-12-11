"""Compare the tracking worker's stored bars and daily summaries with frozen V1."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
import importlib
import sqlite3
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from app import plan_tracking
from test_order_preview_parity import legacy


class PlanPersistenceParity(unittest.TestCase):
    def replay(self, module, path, market):
        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db:
                db.row_factory=sqlite3.Row
                with db:
                    yield db

        plan={'id':'test','revision':2}
        days={'2025-11-26':'WHOLE','2025-11-28':'MORNING'}
        first,last=days
        end={d:int(module.session(market,d,k)[1]) for d,k in days.items()}
        with connect() as db:
            module.ledger.schema(db)
            for i in (1,2):
                db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',(market,'test','stock',i,'time','{}'))

        def bar(day,offset,**changes):
            return dict(dict(period='5m',day=day,close_time=end[day]+offset,close=8.4,
                             high=9.25,low=5,full_session=True,open_stop=4.1,close_stop=4.7,stop_hit=None,
                             profit_hit=False,revision=2,error=None,next_retry=None),**changes)

        kwargs={'database_path':lambda:path} if module is plan_tracking else {}
        results=[]
        def run(rows,clock=None,record=plan):
            try:
                module.persist(connect,market,record,rows,days,end[last] if clock is None else clock,**kwargs)
            except Exception as exc:
                return type(exc).__name__,str(exc)
            return None

        def record(*args):
            exception=run(*args)
            with connect() as db:
                snapshot=[tuple(map(tuple,db.execute('SELECT day,end,retry_at,hex(value) FROM ledger_plan_bars ORDER BY end'))),
                          tuple(map(tuple,db.execute('SELECT day,hex(value) FROM ledger_plan_daily ORDER BY day')))]
            results.append((exception,snapshot))
        record([],0)
        record([{}],0,{**plan,'revision':1})
        record([{}],0,{**plan,'id':'missing'})
        record([bar(first,-300,next_retry=2**54+1),bar(first,0)],end[first]-.01)
        record([bar(first,0,close_stop=6.35,profit_hit=True)],end[first])
        record([bar(last,0,period='1w')])
        record([bar(last,-700,period='1mo')])
        record([bar(last,-300,error='缺失',close=None,low=None,high=None,next_retry=end[last]+.5)])
        with connect() as db:
            raw=module.ledger.dump(bar(first,-900,note='扩展字段',unknown=2**100)).encode('utf-16')
            db.execute('INSERT INTO ledger_plan_bars VALUES(?,?,?,?,?,?)',(market,'test',end[first]-900,first,0,raw))
        record([bar(first,-500,open_stop=.0000001096),bar(last,-200)])
        with connect() as db:
            db.execute("CREATE TRIGGER refuse_day BEFORE INSERT ON ledger_plan_daily BEGIN SELECT RAISE(ABORT,'daily failure'); END")
        record([bar(first,-100),bar(last,-100)])
        with connect() as db:
            db.execute('DROP TRIGGER refuse_day')
        record([bar(first,-100),bar(last,-100)])
        record([bar(first,-30),{**bar(last,-30),'day':'missing'}])
        record([bar(first,-30),{k:v for k,v in bar(last,-30).items() if k!='close_time'}])
        # Distinct observer batches can arrive on different worker threads.
        with ThreadPoolExecutor(max_workers=3) as executor:
            outcomes=list(executor.map(lambda offset:run([bar(first,offset)]),[-10,-20,-40]))
        self.assertEqual(outcomes,[None]*3)
        record([])
        with connect() as db:
            db.execute("UPDATE ledger_plan_bars SET value=CAST(x'ff' AS TEXT) WHERE end=?",(end[first]-900,))
        record([bar(first,-8)])
        self.assertEqual(results[-1][0][0],'OperationalError')
        return results

    def test_revisions_session_boundaries_concurrent_writes_and_rollback(self):
        old=importlib.import_module(legacy().__package__+'.plan_tracking')
        with tempfile.TemporaryDirectory() as tmp,patch.object(plan_tracking,'plan_persist',wraps=plan_tracking.plan_persist) as native:
            for market in ('US','CN'):
                expected=self.replay(old,Path(tmp)/('old'+market),market)
                actual=self.replay(plan_tracking,Path(tmp)/('new'+market),market)
                for i,(a,b) in enumerate(zip(actual,expected,strict=True)):
                    with self.subTest(market=market,step=i):self.assertEqual(a,b)
            self.assertGreaterEqual(native.call_count,30)
