"""Offline V2 drawing regression. Synthetic OHLCV only, no brokerage or saved charts."""
import json
import unittest

import nasmarket_scan_native as native
from replay_chan import window, check_geometry


class ChanGeometry(unittest.TestCase):
    def test_agent_evidence_never_uses_the_unlocked_endpoint(self):
        # The first closed right bar witnesses the successor reversal.
        # The extreme itself is still not the confirmation time.
        values = [10]
        for a, b in zip([12,6,11,7,10,8,14,12,16], [6,11,7,10,8,14,12,16,11]):
            values.extend(a + (b-a)*step/4 for step in range(4))
        rows = [[1700000000+60*i,v,v,v,v,1] for i,v in enumerate(values)]
        def read(n):
            r = rows[:n]
            anchors = native.history_anchors(r)
            plain = json.loads(native.chan_report(r,anchors,'1m',True,False,len(anchors),True))
            checked = json.loads(native.chan_report(r,anchors,'1m',True,False,len(anchors),True,True))
            audit = checked.pop('audit')
            self.assertEqual(checked,plain)
            return audit
        self.assertEqual(read(10)['pens'],[])
        first = read(11)['pens'][0]
        self.assertEqual((first['to'],first['known_bar'],first['lag_bars']),(rows[5][0],rows[10][0],5))
        self.assertEqual(read(18)['centers'],[])
        zone = read(19)['centers'][0]
        self.assertEqual((zone['low'],zone['high'],zone['known_bar']),(7,11,rows[18][0]))
        self.assertIsNone(read(34)['centers'][0]['exit'])
        self.assertEqual(read(35)['centers'][0]['exit']['known_bar'],rows[34][0])
        self.assertEqual(read(36)['pens'][0],first)

    def test_band_begins_at_first_touch_without_moving_strokes(self):
        for sign in (1,-1):
            values=[664.45,670,672.3,674.17,672.472,675.09]
            rows=[[1700000000+i*60,v,v,v,v,1] for i,p in enumerate(values)
                  for v in [p if sign==1 else 1400-p]]
            rows[2][2 if sign==1 else 3]+=sign*0.2
            chain=[(i,2 if (i in (3,5))==(sign==1) else 3) for i in (0,3,4,5)]
            z=json.loads(native.chan_report(rows,chain,'1m',True,False,4))['platforms'][0]
            self.assertEqual(z['origin_time'],rows[0][0])
            self.assertEqual(z['band_start'],rows[2][0])
            self.assertEqual((z['start'],z['end']),(0,3))

    def test_qqq_scenario_above_previous_center(self):
        values=[663.6009,664.33,663.07,669.15,664.45,674.17,672.472]
        rows=[[1700000000+i*60,v,v,v,v,1] for i,v in enumerate(values+[672.98])]
        chain=[(i,2 if i%2 else 3) for i in range(len(values))]
        report=json.loads(native.chan_report(rows,chain,'1m',True,False,len(chain)))
        self.assertEqual(report['last_range'],[672.98,672.98])
        self.assertIn('B3',report['branches'][0]['routes'][0][0])
        self.assertEqual(len(report['branches'][1]['routes']),3)
        up,side,down=report['paths']
        self.assertIn('674.17',up['trigger'])
        self.assertIn('664.33',side['trigger'])
        self.assertIn('663.6009',down['trigger'])

    def test_optional_overlay_uses_directional_inclusion(self):
        rows=[[1700000000+i*60,l,h,l,h,1] for i,(h,l) in enumerate(
            [(3,1),(6,3),(5,4),(4,2),(3,1),(4,0),(6,2)])]
        args=(rows,[(1,2),(5,3)],'1m',False,False,2)
        basic=json.loads(native.chan_report(*args))
        chart=json.loads(native.chan_report(*args,True))
        detail=chart.pop('inclusion')
        self.assertEqual(chart.pop('pen_divergences'), [])
        self.assertEqual(basic,chart)
        self.assertEqual(detail['groups'],[[rows[1][0],rows[2][0],6,4,1],[rows[4][0],rows[5][0],3,0,-1]])
        self.assertEqual(detail['turns'],[[rows[1][0],6,True,False],[rows[5][0],0,False,True]])

    def test_local_divergence_uses_visible_reference_strokes(self):
        closes=[100]*35+[104,108,112,116,120,115,110,105,100,101,102,103,104,105,106,107,108]
        rows=[[1700000000+i*60,v,v,v,v,1] for i,v in enumerate(closes)]
        rows[-1][2]=121
        def chart(visible):
            return json.loads(native.chan_report(rows,[(34,3),(39,2),(44,3),(51,2)],'1m',False,False,visible,True))
        self.assertEqual(chart(3)['pen_divergences'],[])
        result=chart(4)
        point,=result['pen_divergences']
        self.assertEqual([point['time'],point['price']],result['strokes'][-1])
        self.assertEqual(point['side'],'top')
        self.assertTrue(point['pending'])
        self.assertIsNone(point['known_bar'])

    def test_six_candles_after_inclusion(self):
        def anchors(values,six):
            rows=[[1700000000+i*300,v,v,v,v,1] for i,v in enumerate(values)]
            return native.history_anchors(rows,six)
        self.assertEqual(anchors([3,1,2,3,5,4],True), [(1,3),(4,2)])
        self.assertLess(len(anchors([3,1,2,3,5,4],False)),2)
        self.assertLess(len(anchors([3,1,2,2,5,4],True)),2)

    def test_new_pen_counts_raw_wicks_and_disjoint_merged_fractals(self):
        def chain(values):
            return native.history_anchors([[i+1,v,v,v,v,1] for i,v in enumerate(values)])
        self.assertEqual(chain([3,1,2,2,3,5,4]), [(1,3),(5,2)])
        self.assertLess(len(chain([3,1,2,2,2,5,4])),2)
        self.assertLess(len(chain([3,1,2,3,5,4])),2)

    def test_entry_touch_is_not_an_earlier_structural_seed(self):
        for sign in (1,-1):
            for touch in (True,False):
                values=[1,4,0,10,3,7 if touch else 4,11,5,9,6]
                rows=[[1700000000+i*1800,v,v,v,v,1] for i,x in enumerate(values)
                      for v in [20+sign*x]]
                anchors=[(i,2 if (i in (1,3,6,8))==(sign==1) else 3)
                         for i in (0,1,2,3,4,6,7,8,9)]
                def report(n):
                    return json.loads(native.chan_report(rows,anchors,'30m',False,False,n))['platforms'][-1]
                z=report(len(anchors))
                self.assertEqual(z['entry_start'],rows[5][0] if touch else None)
                self.assertEqual(z['origin_time'],rows[6][0])
                self.assertEqual(z['formed_bar'],rows[9][0])
                self.assertEqual([z['low'],z['high']],sorted([20+6*sign,20+9*sign]))
                self.assertIsNone(report(4)['entry_start'])

    def test_feature_gap_waits_for_reverse_fractal(self):
        for sign in (1,-1):
            def segments(prices):
                rows=[[1700000000+i*300,v,v,v,v,1] for i in range(len(prices))
                      for v in [100+sign*prices[i]]]
                chain=[(i,2 if (i%2==1)==(sign==1) else 3) for i in range(len(rows))]
                return json.loads(native.chan_report(rows,chain,'5m',False,False,len(rows)))['segments']
            simple=segments([0,6,2,12,5,9,3])
            self.assertEqual((simple[0]['end'],simple[0]['reason']),(3,'fractal'))
            gap=[0,6,2,12,8,10,4]
            self.assertEqual(segments(gap)[0]['reason'],'gap_wait')
            self.assertIsNone(segments(gap)[0]['confirmed'])
            confirmed=segments(gap+[7,5,9])
            self.assertEqual(confirmed[0]['reason'],'gap')
            self.assertEqual(confirmed[0]['confirmed'],9)
            self.assertEqual(confirmed[1]['start'],confirmed[0]['end'])
            self.assertEqual(segments([0,6,2,12,-1])[0]['reason'],'origin')
            restarted=segments([0,6,2,12,-1,15,3,9,1])
            self.assertEqual((restarted[-1]['start'],restarted[-1]['end']),(5,8))

    def test_minute_retest_checks_turns_gaps_and_future_cutoff(self):
        for sign,kind in [(1,'二买'),(-1,'二卖')]:
            def bars(anchors, step):
                rows=[]
                for (i,a),(j,b) in zip(anchors,anchors[1:]):
                    for k in range(i,j,step):
                        v=100+sign*(a+(b-a)*(k-i)/(j-i))
                        rows.append([1700000100+k*60,v,v,v,v,100])
                return rows
            path=[(0,10),(30,15),(60,5),(90,14),(120,6),(150,16),
                  (180,3),(210,15),(240,7),(265,12)]
            upper=bars(path,5)
            lower=bars(path[:7]+[(190,10),(200,8),(210,15),(220,10),
                                  (230,12),(240,7),(250,11),(255,9),(265,12),(300,1)],1)
            def check(rows):
                # The preceding high can independently qualify on the other side.
                return [point for point in json.loads(native.chan_retest_checks(upper,rows,True))
                        if point['kind']==kind]
            hit=check(lower)
            self.assertEqual(len(hit),1)
            self.assertEqual((hit[0]['kind'],hit[0]['state']),(kind,'candidate'))
            self.assertEqual(hit, check(lower[:261]))
            self.assertFalse(check(lower[:199]+lower[200:]))
            self.assertFalse(check(lower[:260]))
            breached=[r[:] for r in lower]
            breached[259][3 if sign==1 else 2]=100+sign*2
            self.assertFalse(check(breached))
            self.assertEqual(check(bars(path+[(300,1)],1))[0]['state'],'pending')

    def test_retest_without_first_point_is_explained_not_promoted(self):
        for sign, code in [(1,'B2'),(-1,'S2')]:
            prices=[100+sign*x for x in [8,0,7,3]]
            rows=[[1700000000+i*300,v,v,v,v,100] for i,v in enumerate(prices)]
            chain=[(i,2 if (i%2==0)==(sign==1) else 3) for i in range(4)]
            d=json.loads(native.chan_report(rows,chain,'5m',False,False,4))
            self.assertFalse(d['candidates'])
            self.assertEqual(d['retests'][-1]['side'],code)
            self.assertEqual(d['retests'][-1]['prior_time'],rows[1][0])

    def test_fast_swings_do_not_stop_at_matching_six_strokes(self):
        rows=[[1700000000+i*300,v,v,v,v,100] for i in range(400)
              for v in [100+abs(i%12-6)]]
        sample,chain,count=window(rows)
        self.assertGreaterEqual(len(sample),319)
        self.assertGreaterEqual(count,7)

    def test_first_point_compares_entry_and_exit_only(self):
        for sign, side in [(1, '卖'), (-1, '买')]:
            def evaluate(incoming, inner, low=105, extreme=121):
                values = [90,96,92,95,93,120,low,115,108,extreme,110,118,112]
                prices = [200 + sign*v for v in values]
                hist = [0.] * 60
                hist[45], hist[47], hist[49] = sign*incoming, sign*inner, sign*4
                return [(i,k) for i,k,_,_ in native.chan_signals(
                    prices, native.chan_zones(prices), list(range(40,53)), hist)
                    if not k.startswith('三')]
            self.assertEqual(evaluate(8,2), [(9,'一'+side),(11,'二'+side)])
            self.assertFalse(evaluate(2,8))
            self.assertFalse(evaluate(8,8,low=96))
            self.assertFalse(evaluate(8,8,extreme=119))

    def test_watch_plan_uses_observable_pivots_only(self):
        from app.scan_engine import series, evaluate
        from app.ledger import PlanCondition
        # The last low is above the completed overlap. Only the following
        # opposite stroke allows it into the live candidate set.
        turns = [10, 0, 8, 3, 7, 4, 12, 9, 15, 13]
        bars = []
        for a,b in zip(turns, turns[1:]):
            for k in range(14):
                t = len(bars)+1
                v = 100+a+(b-a)*k/14
                bars.append(dict(time=t, close_time=t, open=v, high=v+.01,
                                 low=v-.01, close=v, volume=1, confirmed=True))
        for code in ('B1','B2','B2S','B3','S1','S2','S2S','S3'):
            item = PlanCondition(id='entry',period='5m',source='CHANLUN',signal=code)
            left = dict(name=item.source,line=item.signal,params=item.params)
            rule = dict(left=left,op='gte',right=dict(name='NUMBER',value=1))
            plan = dict(periods=['5m'],rules=[rule],live=False,lookback=5)
            values = series(bars,left)
            self.assertEqual(values[:79],[None]*79)
            self.assertEqual(values[:107],series(bars[:107],left))
            if code == 'B3':
                self.assertNotIn(1,values[:113])
                self.assertIn(1,values[113:])
            actual = evaluate({'5m':bars},plan,'5m',strict=True)
            self.assertEqual([v['match'] for v in actual],values[-5:])

    def test_second_continuation_requires_impulse_and_hold(self):
        for sign, side in [(1, '卖'), (-1, '买')]:
            def run(extreme, pullback):
                v = [90,96,92,95,93,120,105,115,108,121,110,118,extreme,pullback]
                px = [200+sign*n for n in v]
                hist = [0.] * 60
                hist[45], hist[49] = sign*8, sign*4
                return [(i,k,level) for i,k,_,level in native.chan_signals(
                    px,native.chan_zones(px),list(range(40,54)),hist) if k.startswith('类二')]
            self.assertEqual(run(109,116), [(13,'类二'+side,200+sign*118)])
            self.assertFalse(run(110,116))
            self.assertFalse(run(109,118))

    def test_departure_requires_completed_center_and_first_retest(self):
        for sign, label in [(1, '三买'), (-1, '三卖')]:
            def signals(values):
                prices = [100 + sign * v for v in values]
                return native.chan_signals(prices, native.chan_zones(prices),
                                           list(range(len(prices))), [0.] * len(prices))
            self.assertFalse(signals([0, 8, 3, 12, 9]))
            self.assertFalse(signals([0, 8, 3, 7, 4, 12, 7]))
            self.assertEqual(signals([0, 8, 3, 7, 4, 12, 9])[0][1], label)

    def test_recent_chain_beats_longer_stale_chain(self):
        prices = [97,99,100,98,96,99,96,99,97,96,95,92,94,92,91,90,88,91,90,91,
                  89,90,88,91,94,92,95,98,97,99,97,95,96,94,93,96,95,97,94,97,
                  98,100,99,97,98,97,99,101,98,96,99,100,98,100,97,100,98,101,
                  98,101,98,100,103,102,103,104,106,104,101,104,102,103,106,108,107,109]
        for sign in (1, -1):
            values = [100 + sign*(v-100) for v in prices]
            rows = [[1700000000+i*1800,v,v,v,v,100] for i,v in enumerate(values)]
            sample,chain,count = window(rows)
            self.assertEqual([i for i,_ in chain], [2,16,29,34,73])
            result = json.loads(native.chan_report(sample,chain,'30m',True,False,count))
            check_geometry(sample,chain,result)
            self.assertEqual(result['tail_bars'],2)

    def test_divergence_states_and_symmetry(self):
        for sign, side in [(1, 'top'), (-1, 'bottom')]:
            def evaluate(points, tail=False, stale=False, warm=40):
                prices = [100 + sign*(v-100) for v in points]
                values = [prices[0]]*(warm+1)
                for a,b in zip(prices, prices[1:]):
                    values.extend(a+(b-a)*i/10 for i in range(1,11))
                rows = [[1700000000+i*1800, v, v, v, v, 100] for i,v in enumerate(values)]
                anchors = [(warm+i*10, 2 if (i%2==1)==(sign==1) else 3)
                           for i in range(len(points)-int(tail))]
                return json.loads(native.chan_report(rows, anchors, '30m', True, stale, len(anchors)))['divergence']

            base = [100,120,105]
            for endpoint in (120,119,160):
                self.assertFalse(evaluate(base+[endpoint])['history'])
            self.assertFalse(evaluate(base+[121], warm=5)['history'])
            hit = evaluate(base+[121])['history'][-1]
            self.assertEqual((hit['side'],hit['state'],hit['trend']), (side,'pending',False))
            self.assertAlmostEqual(hit['ratio'], 2.113/10.692, places=3)
            self.assertEqual(evaluate(base+[121,108])['history'][0]['state'], 'candidate')
            self.assertEqual(evaluate(base+[121,108,122])['history'][0]['state'], 'invalid')
            stale = evaluate(base+[121,108], stale=True)
            self.assertEqual(stale['history'][0]['state'], 'stale')
            self.assertEqual(stale['watch'], [])
            trend = evaluate([90,96,92,95,93,120,105,115,108,121,110])['history'][-1]
            self.assertEqual((trend['side'],trend['trend'],trend['state']), (side,True,'candidate'))
            for endpoint,state in [(120,'watch'),(121,'forming'),(160,'strong')]:
                report = evaluate([100,110,101,120,105,endpoint], tail=True)
                watch = next(w for w in report['watch'] if w['side']==side)
                self.assertEqual(watch['state'],state)
                self.assertEqual(watch['threshold'],100+20*sign)
                self.assertFalse(any(h['index']==5 for h in report['history']))

    def test_disconnected_qqq_like_suffix(self):
        rows = [[1700000000+i*1800, v, v+1, v-1, v, 1000]
                for i in range(160) for v in [100 + abs(i%16-8)]]
        anchors = [(8,3),(16,2),(24,3),(32,2),(40,3),(48,2),(56,3),(64,2),(72,3)]
        result = json.loads(native.chan_report(rows, anchors, '30m', True, False, len(anchors)))
        check_geometry(rows, anchors, result)
        self.assertEqual(result['tail_bars'], 87)
        self.assertGreater(len(result['tail']), 5)
        self.assertEqual(len(result['strokes']), len(anchors))
        self.assertTrue(all(p['index'] < len(anchors) for p in result['candidates']))

    def test_early_extreme_survives_every_prefix(self):
        # An early wide swing followed by a long narrow platform reproduces
        # the six-stroke clipping bug. Mirror it to cover both price directions.
        for period, sign, seconds in [('5m', -1, 300), ('30m', 1, 1800), ('1d', 1, 86400)]:
            rows = []
            for i in range(159):
                v = 100 + sign * (abs(i % 12 - 6) + (7 if i == 24 else 0))
                rows.append([1700000000 + i*seconds, v, v+1, v-1, v, 1000+i])
            long_zone = False
            for end in range(20, len(rows)+1):
                with self.subTest(period=period, end=end):
                    sample, chain, count = window(rows[:end])
                    report = json.loads(native.chan_report(sample, chain, period, False, False, count))
                    check_geometry(sample, chain, report)
                    for z in report['platforms']:
                        if z['end'] - z['start'] > 6:
                            long_zone = True
                            self.assertEqual(z['range_high'] if sign > 0 else z['range_low'], 100 + 14*sign)
            self.assertTrue(long_zone, 'fixture did not exercise the former six-stroke cutoff')
