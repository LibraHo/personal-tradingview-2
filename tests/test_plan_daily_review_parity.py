"""Compare the post-close worker's reads, retry status and SQLite values with V1."""
import asyncio
from contextlib import closing, contextmanager
from datetime import datetime, timezone
import importlib
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from app import plan_daily
from test_order_preview_parity import legacy


class DailyReviewParity(unittest.TestCase):
    def replay(self, module, path, market, long_only):
        tracking = importlib.import_module(module.__package__ + '.plan_tracking')

        @contextmanager
        def connect():
            with closing(sqlite3.connect(path)) as db, db:
                db.row_factory = sqlite3.Row
                yield db

        symbol = 'US.TEST' if market == 'US' else 'SH.600000'
        calendar = {'2026-11-30': 'WHOLE', '2026-11-27': 'MORNING', '2026-11-26': 'CLOSED',
                    '2026-11-25': 'WHOLE', '2026-11-24': 'AFTERNOON', '2026-10-14': 'WHOLE'}
        cutoff = int(module.session(market, '2026-11-27', 'MORNING')[1])
        plans = []
        with connect() as db:
            module.ledger.schema(db)
            for ident, mode in enumerate(('regular', 'extended', 'all', 'regular')):
                key = str(ident)
                history = []
                # A revision arrives exactly at the half-day close. Also replay
                # imported versions whose revision and effective-time order differ.
                for index, delta in enumerate((-6*86400, 0, -86400 if ident == 2 else 1, 2*86400)):
                    period = '1d' if index == 0 and ident % 2 else ('1w' if ident % 2 else '1mo')
                    details = dict(tracking_period=period, mode=mode, levels={'take_profit':13})
                    if ident != 3:
                        details['risk'] = {'defense_reference': {'period':'15m', 'condition':{
                            'source':'SMA', 'line':'main', 'params':{'period':1}}}}
                    updated = datetime.fromtimestamp(cutoff + delta, timezone.utc).isoformat()
                    version = dict(id=key, revision=index+1, symbol=symbol, stop=8, side='BUY',
                                   updated_at=updated, details=details,
                                   status='closed' if ident == 3 and index == 2 else 'active')
                    history.append(version)
                    db.execute('INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)',
                               (market, key, symbol, index+1, updated, module.ledger.dump(version)))
                plans.append((market, {**history[-1], 'history':history}))

        steps = []
        for index, (delay, fault) in enumerate(((599,'empty'), (600,'partial'), (601,'stale'),
                                                (3*86400,'missing'), (4*86400,'reference'),
                                                (4*86400,'ok'), (4*86400,'ok'), (4*86400,'bad-date'))):
            reads = []
            class Calendar:
                def days(self, requested):
                    reads.append(('calendar', requested))
                    return {**calendar, 'invalid':'WHOLE'} if fault == 'bad-date' else calendar

            async def fetch(stock, period, mode, **kwargs):
                reads.append(('history', stock, period, mode, kwargs))
                if fault == 'stale':
                    return {'revalidate':True}
                if fault == 'reference' and period != '1d':
                    raise ValueError('fixture unavailable')
                rows = []
                for day, kind in calendar.items():
                    if kind == 'CLOSED' or fault == 'empty' or (day.endswith('30') and fault == 'missing'):
                        continue
                    end = module.session(market, day, kind)[1]
                    for n, session in enumerate(('regular', 'pre', 'post', 'overnight')):
                        if period == '1d' and n:
                            break
                        if period != '1d' and fault == 'partial':
                            continue
                        rows.append(dict(time=end-(n+1)*900, trade_date=day, session=session, mode=mode,
                                         open=10+n, low=8+n, high=13+n, close=11+n, volume=100))
                return {'bars':rows[::-1]}
            now = datetime.fromtimestamp(cutoff+delay, timezone.utc)
            with patch.object(tracking, 'enabled_plans', return_value=plans), patch.object(
                    module.ledger, 'now', return_value=now.isoformat()):
                asyncio.run(module.sweep(connect, Calendar(), fetch, now, long_only=long_only))
            with connect() as db:
                stored = tuple(map(tuple, db.execute(
                    'SELECT id,day,hex(value) FROM ledger_plan_daily ORDER BY id,day')))
                status = tuple(map(tuple, db.execute('SELECT * FROM ledger_plan_daily_status ORDER BY id')))
            steps.append((reads, stored, status))
            if index == 1:
                self.assertTrue(stored)
        return steps

    def test_close_and_recovery(self):
        old = importlib.import_module(legacy().__package__ + '.plan_daily')
        with tempfile.TemporaryDirectory() as tmp:
            for market in ('CN', 'US'):
                for long_only in (False, True):
                    name = f'{market}-{long_only}'
                    current = self.replay(plan_daily, Path(tmp)/('new'+name), market, long_only)
                    reference = self.replay(old, Path(tmp)/('old'+name), market, long_only)
                    for i, (actual, expected) in enumerate(zip(current, reference, strict=True)):
                        with self.subTest(case=name, sweep=i):
                            self.assertEqual(actual, expected)
