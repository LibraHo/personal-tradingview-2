"""Public Rust scanner/ledger boundary. Synthetic OHLCV only."""
import json
import random
import unittest

import nasmarket_scan_native as native
from app.ledger import PlanCondition
from app.scan_engine import evaluate, series, validate_plan


def fixture(sign=1, minutes=1):
    # Three-leg core [7,11]. The return at 12 holds. Its successor at
    # 16 becomes observable on bar 99. A later wick breaks the boundary.
    turns = [12, 6, 11, 7, 10, 8, 14, 12, 16, 9]
    values = [10] + [a + (b-a)*i/12 for a,b in zip(turns,turns[1:]) for i in range(12)]
    rows = []
    for i, v in enumerate(values):
        t = 1704205800 + 60*minutes*i
        p = 100 + sign*v
        rows.append(dict(time=t,close_time=t+60*minutes,open=p,high=p,low=p,close=p,volume=1,confirmed=True))
    return rows


def plan(line, period='1m'):
    item = PlanCondition(id='locked',period=period,source='CHANLUN',signal=line)
    left = dict(name=item.source,line=item.signal,params=item.params)
    rule = dict(left=left,op='gte',right=dict(name='NUMBER',value=1))
    return dict(periods=[period],scope={'market':'US'},rules=[rule],live=True,lookback=1)


class ChanLockedScan(unittest.TestCase):
    def test_locked_codes_validate_without_changing_candidate_defaults(self):
        for period in ('1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'):
            for code in ('B1','B2','B2S','B3','S1','S2','S2S','S3'):
                validate_plan(plan(code,period))
                validate_plan(plan(code+'_LOCKED',period))
            minutes = int(period[:-1]) if period.endswith('m') else {'1d':1440,'1w':10080,'1mo':43200}[period]
            for sign,code in [(1,'B3_LOCKED'),(-1,'S3_LOCKED')]:
                rows = fixture(sign,minutes)[:100]
                watch = plan(code,period)
                points = evaluate({period:rows},watch,period,history_limit=3,strict=True)
                self.assertEqual([x['match'] for x in points],[False,True,False],period)
                proof = points[1]['checks'][0]
                self.assertEqual(proof['period'],period)
                self.assertEqual(proof['locked_signal'],code.removesuffix('_LOCKED'))
                self.assertEqual(proof['known_bar'],rows[98]['time'])
                self.assertEqual(proof['known_close'],rows[98]['close_time'])
        with self.assertRaises(ValueError):
            plan('B3_LOCKED_LOCKED')

    def test_proof_clock_not_pivot_or_later_invalidation(self):
        for sign,code,kind in [(1,'B3_LOCKED','三买'),(-1,'S3_LOCKED','三卖')]:
            data = fixture(sign)
            watch = plan(code)
            operand = watch['rules'][0]['left']
            seq = series(data,operand)
            self.assertEqual(seq[:79],[None]*79)
            self.assertEqual([i for i,v in enumerate(seq) if v],[98])
            for n in range(80,len(data)+1):
                prefix = data[:n]
                tuples = [[r[k] for k in ('time','open','high','low','close','volume')] for r in prefix]
                h = native.history_anchors(tuples)
                evidence = json.loads(native.chan_report(tuples,h,'1m',True,False,len(h)))['analysis']
                active = any(p['kind']==kind and p['state']=='confirmed' and p['known_bar']==prefix[-1]['time']
                             for p in evidence['signals'])
                self.assertEqual(seq[n-1],active)
                point = evaluate({'1m':prefix},watch,'1m',strict=True)[0]
                self.assertEqual(point['match'],active)
            self.assertTrue(any(p['kind']==kind and p['state']=='invalid' for p in evidence['signals']))

    def test_divergence_matches_chart_on_closed_prefixes(self):
        # Mirrored paths exercise both sides without relying on a future pivot.
        for sign in (1, -1):
            rng = random.Random(17)
            rows, tuples, expected = [], [], {}
            price = 100.
            for i in range(260):
                price += sign * rng.uniform(-1, 1)
                t = 1704205800 + 60*i
                rows.append(dict(time=t,close_time=t+60,open=price,high=price,low=price,
                                 close=price,volume=1,confirmed=True))
                tuples.append([t,price,price,price,price,1])
                if i < 79:
                    continue
                h = native.history_anchors(tuples)
                report = json.loads(native.chan_report(tuples,h,'1m',True,False,len(h)))
                for point in report['analysis']['divergences']:
                    if point['known_bar'] != t:
                        continue
                    self.assertLess(point['time'], t)
                    side = point['side'].upper()
                    for kind in ('DIV', 'TREND' if point['trend'] else 'RANGE'):
                        expected.setdefault(f'{kind}_{side}_LOCKED',set()).add(i)
            trend_side = 'BOTTOM' if sign == 1 else 'TOP'
            self.assertIn(252, expected[f'TREND_{trend_side}_LOCKED'])
            for side in ('TOP','BOTTOM'):
                self.assertTrue(expected[f'RANGE_{side}_LOCKED'])
                for kind in ('DIV','TREND','RANGE'):
                    code = f'{kind}_{side}_LOCKED'
                    watch = plan(code)
                    validate_plan(watch)
                    seq = series(rows,watch['rules'][0]['left'])
                    self.assertEqual({i for i,v in enumerate(seq) if v},expected.get(code,set()),code)
                    for i in expected.get(code,()):
                        prefix = rows[:i+1]
                        result = evaluate({'1m':prefix},watch,'1m',strict=True)[0]
                        self.assertTrue(result['match'])
                        check = result['checks'][0]
                        self.assertEqual(check['locked_signal'],code.removesuffix('_LOCKED'))
                        self.assertEqual(check['known_bar'],rows[i]['time'])
                        self.assertEqual(check['known_close'],rows[i]['close_time'])
                        prefix[-1] = dict(prefix[-1],confirmed=False)
                        self.assertFalse(evaluate({'1m':prefix},watch,'1m',strict=True)[0]['match'])
            with self.assertRaises(ValueError):
                plan('DIV_BOTTOM')

    def test_live_and_incomplete_inputs_do_not_confirm(self):
        rows = fixture()[:99]
        watch = plan('B3_LOCKED')
        operand = watch['rules'][0]['left']
        rows[-1]['confirmed'] = False
        self.assertIsNone(series(rows,operand)[-1])
        point = evaluate({'1m':rows},watch,'1m',strict=True)[0]
        self.assertEqual(point['time'],rows[-2]['time'])
        self.assertFalse(point['match'])
        rows[-1]['confirmed'] = True
        rows[-1]['time'] += 60
        rows[-1]['close_time'] += 60
        self.assertFalse(evaluate({'1m':rows},watch,'1m',strict=True)[0]['match'])
        rows[-1]['time'] = rows[-2]['time']
        with self.assertRaises(ValueError):
            series(rows,operand)

    def test_cross_period_rule_only_after_source_close(self):
        rows = fixture()[:99]
        watch = plan('B3_LOCKED','5m')
        watch['rules'][0]['period'] = '1m'
        base = [dict(rows[-1],time=rows[-1]['time']-240,close_time=rows[-1]['close_time']-1)]
        data = {'1m':rows,'5m':base}
        self.assertFalse(evaluate(data,watch,'5m',strict=True)[0]['match'])
        base[0]['close_time'] += 1
        self.assertTrue(evaluate(data,watch,'5m',strict=True)[0]['match'])

    def test_one_monitor_event_for_one_proof_across_decision_bars(self):
        self.check_single_event(fixture(minutes=5)[:99], 'B3_LOCKED')
        rng = random.Random(17)
        source = []
        price = 100.
        for i in range(96):
            price += rng.uniform(-1, 1)
            t = 1704205800 + 300*i
            source.append(dict(time=t,close_time=t+300,open=price,high=price,low=price,
                               close=price,volume=1,confirmed=True))
        self.check_single_event(source, 'DIV_BOTTOM_LOCKED')
        self.check_single_event(source, 'RANGE_BOTTOM_LOCKED')

    def check_single_event(self, source, code):
        import sqlite3
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from types import SimpleNamespace
        from app.scan_service import ScanService
        base = [dict(source[-1],time=source[-1]['time']+240+60*i,
                     close_time=source[-1]['close_time']+60*i) for i in range(2)]
        watch = dict(plan(code),id='p',version=1,name=code,lookback=2)
        watch['rules'][0]['period'] = '5m'
        decisions = evaluate({'1m':base,'5m':source},watch,'1m',strict=True)
        for point in decisions:
            self.assertTrue(point['match'])
            proof = point['checks'][0]
            self.assertEqual(proof['known_bar'],source[-1]['time'])
            self.assertEqual(proof['known_close'],source[-1]['close_time'])
        monitor = dict(id='m',activated_at=1,interval_seconds=30,enabled=True,
                       name='监控',event_mode='each_bar')
        with TemporaryDirectory() as tmp:
            connect = lambda: sqlite3.connect(Path(tmp)/'events.db')
            service = ScanService(SimpleNamespace(connect_db=connect),None)
            service.init()
            for _ in range(2):
                service.record(monitor,watch,dict(symbol='US.SPY',period='1m',session_mode='regular'),
                               decisions)
            with connect() as db:
                events = db.execute('SELECT payload FROM scan_events').fetchall()
                self.assertEqual(len(events),1)
                proof = json.loads(events[0][0])['checks'][0]
                self.assertEqual(proof['locked_signal'],code.removesuffix('_LOCKED'))
                self.assertEqual(proof['known_bar'],source[-1]['time'])

    def test_preferred_history_is_not_a_warmup_requirement(self):
        import asyncio
        from unittest.mock import patch
        from app import scan_service

        requests = []
        class Rows(list):
            valid_until = float('inf')
            def check(self):
                pass
            async def older(self, needed):
                requests.append(needed)
                return False

        service = object.__new__(scan_service.ScanService)
        with patch.object(scan_service,'ScanBars',Rows):
            for open_tail in (False,True):
                data = Rows(fixture()[:99 + open_tail])
                data[-1]['confirmed'] = not open_tail
                original = plan('B3_LOCKED')
                result = asyncio.run(service.evaluate_history({'1m':data},original,'1m',None,'US.SPY'))
                self.assertTrue(result[0]['match'])
                self.assertNotIn('_chan_us',original)
        self.assertEqual(requests,[639,640])
