import asyncio
import sqlite3
import unittest
from datetime import datetime
from types import SimpleNamespace
from zoneinfo import ZoneInfo

from app.industry_liquidity import collect, history, snapshot, liquidity_report
from app.structure import ReportContext, report_anchors, structure_evidence
from chan_reference import candidates, centers, volume_state


class FlowHistory(unittest.TestCase):
    def test_flow_values(self):
        from app.industry_liquidity import _flow_rows
        sample = dict(code='BK1234', klines=['2026-12-08,-', '2026-12-09,0', '2026-12-10,-30.2', '2026-12-11,45'])
        self.assertEqual(_flow_rows('BK1234', sample), {'2026-12-09': 0, '2026-12-10': -30.2, '2026-12-11': 45})
        with self.assertRaises(ValueError):
            _flow_rows('BK1235', sample)


class Structure(unittest.TestCase):
    def test_both_directions(self):
        prices = [120, 110, 118, 108, 112, 95, 101, 91, 97, 89, 95, 92, 110, 105]
        for sign, label in [(1, '买'), (-1, '卖')]:
            p = [sign*x for x in prices]
            hist = [-sign*(2 if i <= 75 else 1) for i in range(110)]
            zones = centers(p)
            signals = candidates(p, zones, list(range(40, 110, 5)), hist)
            # The retest stays outside the center and also holds above/below
            # the second point after an impulse. Both designations apply.
            self.assertEqual([(s['index'], s['kind']) for s in signals if label in s['kind']],
                             [(9, '一'+label), (11, '二'+label), (13, '三'+label), (13, '类二'+label)])
            self.assertFalse(any(s['kind']=='一'+label for s in candidates(p,zones,list(range(14)),hist)))

    def test_rust_crop_preserves_original_basis_and_rejects_touch(self):
        for sign,label in ((1,'三买'),(-1,'三卖')):
            prices = [200+sign*v for v in [110,90,105,95,120,112,129]]
            rows = [[10+i,v,v,v,v,100] for i,v in enumerate(prices)]
            anchors = [(i,2 if (i%2==0)==(sign==1) else 3) for i in range(7)]
            def view(count):
                return structure_evidence(rows, anchors, dict(period='30m'), 'Asia/Shanghai', count)
            self.assertEqual(view(7)['candidates'][0]['kind'],label)
            self.assertEqual(view(3)['candidates'][0]['basis'],view(7)['candidates'][0]['basis'])
            # Reach the exact invalidation boundary without putting open or
            # close outside the candle's high/low range.
            last, touch = prices[-1], prices[2]
            rows.append([17,last,max(last,touch),min(last,touch),last,1])
            self.assertFalse(view(7)['candidates'])
            self.assertEqual(view(7)['observations'][0]['state'],'invalid')

    def test_visible_retest_uses_pre_breakout_zone(self):
        from chan_reference import visible_structure
        for sign, kind in [(1,'三买'), (-1,'三卖')]:
            prices = [sign*v for v in [3710,3477,3585,3455,3686,3578,3679,3604]]
            zones, signals = visible_structure(prices, [dict(index=0,kind='一买')], 7)
            self.assertEqual((zones[0]['start'], zones[0]['end']), (3,6))
            self.assertEqual(sorted([sign*3604,sign*3679]), [zones[0]['low'],zones[0]['high']])
            self.assertEqual([(s['index'],s['kind'],s['boundary']) for s in signals], [(6,kind,sign*3585)])
            prices[-1] = sign*3585
            self.assertEqual(visible_structure(prices, [], 7)[1], [])
        self.assertEqual(visible_structure([], [], 0), ([], []))

    def test_retest_status_with_prior_and_current_centers(self):
        from chan_reference import _assess
        prices = [3641.13,3627.4,3644.41,3613.72,3644.24,3628.2,3679.27,3650.61,3661.16,3604.43,3634.02]
        rows = [[i+1,v,v,v,v,1] for i,v in enumerate(prices)]
        zones = [dict(start=0,end=6,low=3627.4,high=3641.13)]
        points = [dict(index=3,kind='三买',boundary=3641.13),
                  dict(index=6,kind='三卖',boundary=3650.61,source_start=1)]
        active, other = _assess(rows,list(range(len(rows))),prices,zones,points,4,False)
        self.assertFalse(active)
        self.assertEqual([p['state'] for p in other],['invalid','pending'])
        self.assertEqual(other[0]['invalid_at'],10)
        self.assertEqual(other[1]['basis']['low'],3650.61)
        self.assertEqual(other[1]['basis']['end'],9)
        prices.append(3618.)
        rows.append([12,3618.,3618.,3618.,3618.,1])
        active, _ = _assess(rows,list(range(len(rows))),prices,zones,points,4,False)
        self.assertEqual([p['kind'] for p in active],['三卖'])
        rows.append([13,3618.,3650.61,3618.,3618.,1])
        active, _ = _assess(rows,list(range(len(prices))),prices,zones,points,4,False)
        self.assertFalse(active)

    def test_report_context(self):
        rows = [[1700000000+i*300, v, v+.1, v-.1, v, i+1]
                for i in range(80) for v in [100+abs(i%10-5)]]
        host = SimpleNamespace(sample=lambda body,p,n:dict(period=p,bars=rows[-n:]),
                               confirmed_bars=lambda f:f['bars'][:-1])
        context = ReportContext(host)
        body = SimpleNamespace(symbol='US.DEMO',period='5m')
        first = context.sample(body,'5m',80)['structure']
        self.assertIs(context.primary,first)
        self.assertEqual(first['as_of'],rows[-2][0])
        self.assertEqual(len(first['paths']),3)
        self.assertGreater(len(first['strokes']),7)
        second = context.sample(body,'30m',40)['structure']
        self.assertEqual(second['period'],'30m')
        self.assertIs(context.primary,first)
        self.assertEqual(report_anchors([]),[])
        self.assertIsNone(ReportContext(host).primary)

    def test_volume(self):
        rows = [[i+1, 10, 11, 9, 10, 100] for i in range(20)]
        rows += [[21, 10, 11, 9, 10, 210], [22, 9, 11, 9, 11, 180],
                 [23, 11, 11, 9, 9, 170], [24, 10, 11, 9, 10, None]]
        states = structure_evidence(rows, [], dict(period='1d'), 'Asia/Shanghai')['volume']
        self.assertEqual(states,volume_state(rows, '1d', ZoneInfo('Asia/Shanghai')))
        self.assertEqual([s['state'] for s in states], ['放量分歧','看多一致','看空一致','样本不足'])
        for stale in [True,False]:
            facts = structure_evidence(rows, [(0,2),(5,3),(10,2),(15,3)],
                                       dict(period='1d', stale=stale), 'Asia/Shanghai')
            self.assertEqual(len(facts.get('paths', [])), 0 if stale else 3)

class Liquidity(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.days = {f'2026-12-{i:02d}':'WHOLE' for i in (1,2,3,4,7,8)}
        self.service = SimpleNamespace(db=lambda:self.db, radar=self,
                                       calendar=SimpleNamespace(days=lambda _:self.days))
        self.mode = 'valid'
        self.amount = 100

    def heatmap(self,market,kind,page):
        return dict(rows=[dict(symbol=page or 'a',turnover=self.amount if not page else 300),
                          *([dict(symbol='missing')] if page else [])],
                    total=4 if self.mode=='partial' else 3, stale=self.mode=='stale',
                    next_page='b' if not page or self.mode=='loop' else '')

    def test_rest_cache_expires_at_next_session(self):
        from nasmarket_scan_native import radar_rest
        def stamp(day,h,m):
            return datetime(2026,12,day,h,m,tzinfo=ZoneInfo('Asia/Shanghai')).timestamp()
        self.assertTrue(radar_rest(stamp(14,20,0),stamp(14,15,5),False,None))
        self.assertFalse(radar_rest(stamp(14,20,0),stamp(14,14,59),False,None))
        self.assertTrue(radar_rest(stamp(14,9,20),stamp(11,15,1),False,None))
        self.assertFalse(radar_rest(stamp(14,9,30),stamp(11,15,1),False,None))
        self.assertTrue(radar_rest(stamp(14,10,0),stamp(11,15,1),False,['2026-12-11','2026-12-15']))
        self.assertTrue(radar_rest(stamp(14,12,0),stamp(14,11,33),False,None))
        self.assertFalse(radar_rest(stamp(14,13,0),stamp(14,11,33),False,None))

    def test_calendar_idempotence_and_ratios(self):
        self.assertFalse(collect(self.service,'CN',datetime(2026,12,1,15,14)))
        for day in range(1,9):
            self.amount = 200 if day==8 else 100
            for _ in range(2):
                collect(self.service,'CN',datetime(2026,12,day,15,15))
        data = history(self.service.db,'CN')['days']
        self.assertEqual(len(data),6)
        row = data[0]['rows'][0]
        self.assertEqual((row['share'],row['relative'],row['change']),(.4,2,1))
        self.assertIsNone(data[1]['rows'][0]['relative'])
        self.assertIsNone(data[0]['rows'][2]['share'])
        self.assertEqual(history(self.service.db,'US')['days'],[])

    def test_preview_and_schedule(self):
        now = datetime(2026, 12, 1, 15, 15)
        self.trading_days = lambda _: self.days
        plan = liquidity_report(self, self.service.db, 'CN', 'schedule', now)
        self.assertEqual(plan['upcoming'], sorted(self.days)[1:])
        preview = liquidity_report(self, self.service.db, 'CN', 'latest', now)
        self.assertEqual(preview['day'], '2026-12-01')
        self.assertEqual(preview['rows'][0]['share'], .25)
        self.assertEqual(history(self.service.db, 'CN')['days'], [])

    def test_opend_daily_history_is_separate_and_complete(self):
        from app.industry_liquidity import archive_bars, DDL
        self.db.execute(DDL)
        self.db.execute('INSERT INTO industry_daily VALUES(?,?,?,?,?)',
                        ('CN','2026-12-14','opend',1,'{"a":{"name":"a"},"b":{"name":"b"}}'))
        self.db.execute('CREATE TABLE bars(scope,symbol,period,mode,origin,time,turnover,close)')
        for n in range(21):
            for code in ('a','b') if n else ('a',):
                self.db.execute("INSERT INTO bars VALUES('opend/qfq/2026-12-14',?,'1d','regular','opend',?,?,100)",
                                (code,1797177600-n*86400,10 if code=='a' else 30))
        for _ in range(2):
            archive_bars(self.service.db)
        series = liquidity_report(self, self.service.db, 'CN', 'bars')['days']
        self.assertEqual(len(series), 20)
        self.assertEqual(series[0]['rows'][0]['share'], .25)
        self.assertEqual(series[0]['rows'][0]['rise'], 0)
        self.assertEqual(self.db.execute('SELECT count(*) FROM industry_daily').fetchone()[0],1)

    def test_flow_directory_excludes_concepts_and_partial_merge_is_lossless(self):
        import json
        from nasmarket_scan_native import flow_directory, flow_merge
        html = '<div class="pop-cont"><a href="/bkzj/BK1234.html">A</a></div><a href="/bkzj/BK9999.html">B</a>'
        self.assertEqual(flow_directory(html), ['BK1234'])
        old = [dict(day='2026-12-11', captured=1, rows=[dict(symbol='BK1234',flow=1),dict(symbol='BK1111',flow=2)])]
        patch = [dict(day='2026-12-11', rows=[dict(symbol='BK1234',flow=-4)])]
        result = json.loads(flow_merge(json.dumps(old),json.dumps(patch),2))
        self.assertEqual({r['symbol']:r['flow'] for r in result[0]['rows']},{'BK1234':-4,'BK1111':2})

    def test_background_flow_persists_and_restores(self):
        from unittest.mock import patch
        from app import industry_liquidity as m
        def empty():
            return dict(days=[], total=0, loaded=0, busy=False, updated=0, retry=0)
        def feed(path):
            if 'ulist' in path:
                return dict(total=1,diff=[dict(f12='BK1234', f14='行业',f62=123,f124=1797233997)])
            return dict(code='BK1234', klines=['2026-12-14,123'])
        with patch.object(m,'_flow_state',empty()), patch.object(m,'_flow_codes',return_value=['BK1234']),patch.object(m,'_eastmoney',feed), patch.object(m.time,'sleep'):
            with patch.object(m.threading,'Thread') as thread:
                self.assertTrue(m.flow_report(self.service.db, True)['busy'])
                thread.return_value.start.assert_called_once()
                job = thread.call_args.kwargs
            job['target'](*job['args'])
            self.assertEqual(m._flow_state['loaded'],1)
        with patch.object(m,'_flow_state',empty()),patch.object(m.threading,'Thread') as worker:
            cached = m.flow_report(self.service.db)
            self.assertEqual(cached['days'][0]['rows'][0]['flow'],123)
            worker.assert_not_called()

    def test_bad_snapshot(self):
        for mode in ['loop','partial','stale']:
            self.mode = mode
            with self.assertRaises(ValueError):
                snapshot(self,'CN',datetime.now())


class Lifecycle(unittest.IsolatedAsyncioTestCase):
    async def test_collection_stops_with_market(self):
        from app.industry_liquidity import daily_collection
        from unittest.mock import patch
        running = asyncio.Event()
        finished = asyncio.Event()

        async def scheduled(service):
            try:
                running.set()
                await asyncio.Event().wait()
            finally:
                finished.set()

        with patch('app.industry_liquidity.schedule',scheduled):
            async with daily_collection(object()):
                await asyncio.wait_for(running.wait(),1)
            self.assertTrue(finished.is_set())
