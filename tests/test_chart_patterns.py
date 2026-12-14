import unittest
from app.analysis_drawings import confirmed_bars, drawing_proposals, pattern_proposals


def sample(prices, mirror=False):
    rows = []
    for (a, opening), (b, closing) in zip(prices, prices[1:]):
        for i in range(a,b):
            v = opening+(closing-opening)*(i-a)/(b-a)
            if mirror:
                v = 240-v
            rows.append([1000+i,v,v+.35,v-.35,v,100])
    v = 240-prices[-1][1] if mirror else prices[-1][1]
    return rows+[[1000+prices[-1][0],v,v+.35,v-.35,v,100]]


class ChartPatternsTest(unittest.TestCase):
    def check(self, pivots, name, status, mirror=False):
        rows = sample(pivots, mirror)
        frame = {'period':'1d','stale':False,'bars':rows+[rows[-1][:]]}
        candidates = pattern_proposals(confirmed_bars(frame))
        result = drawing_proposals({'frames':[frame]}, 'patterns', None)
        self.assertEqual(result['proposals'], candidates)
        found = next(c for c in candidates if c['label']==name)
        self.assertEqual(found['status'],status)
        self.assertTrue(all(a['time'] in {r[0] for r in rows} for line in found['lines'] for a in line['points']))

    def test_double_and_multiple_turns(self):
        base = [(0,110),(4,98),(9,108),(14,98.3),(18,104)]
        for mirror,single,multiple in [(False,'W 底','多重底'),(True,'M 顶','多重顶')]:
            self.check(base,single,'候选',mirror)
            self.check(base+[(22,110)],single,'收盘突破颈线',mirror)
            self.check(base+[(21,108),(26,98.2),(32,112)],multiple,'收盘突破颈线',mirror)

    def test_flag_and_trend(self):
        flag=[(0,90),(7,110),(10,105),(13,109),(16,104),(19,108),(22,103),(25,111)]
        trend=[(0,105),(4,99),(8,106),(13,101),(18,108),(23,103),(27,110)]
        for mirror,flag_name,trend_name in [(False,'上升旗形','上升支撑趋势线'),(True,'下降旗形','下降压力趋势线')]:
            self.check(flag,flag_name,'收盘突破旗面',mirror)
            self.check(trend,trend_name,'有效测试',mirror)

    def test_macd_divergence_confirmation(self):
        from app.stock_watch_signals import divergence_lines
        for name,sign in [('顶背离',1),('底背离',-1)]:
            bars=[{'high':50+sign*v+1, 'low':50+sign*v-1} for v in [1,2,6,3,1,2,8,2,1]]
            dif=[sign*v for v in [0,1,5,2,0,1,4,2,0]]
            for n in range(1,10):
                self.assertEqual(divergence_lines(bars[:n],dif[:n])[name],([0]*8+[1])[:n])
            dif[6]=dif[2]
            self.assertFalse(any(divergence_lines(bars,dif)[name]))

    def test_local_reversals_exclude_neckline_extension(self):
        rows = sample([(0,110),(4,98),(7,108),(9,98.3),(23,106)])
        w = next(p for p in pattern_proposals(rows) if p['label']=='W 底')
        self.assertEqual((w['span'],w['visible'],w['group']),(6,False,'局部'))
        trend = sample([(0,105),(4,99),(8,106),(13,101),(18,108),(23,103),(27,110)])
        self.assertTrue(next(p for p in pattern_proposals(trend) if p['label']=='上升支撑趋势线')['visible'])

    def test_engulfing_and_closed_only(self):
        for sign,name in [(1,'看涨吞没'),(-1,'看跌吞没')]:
            rows=[]
            for i,(o,c) in enumerate([(6,5),(5,4),(4,3),(3,2),(2,4)]):
                a,b=100+sign*o,100+sign*c
                rows.append([1000+i,a,max(a,b)+1,min(a,b)-1,b,100])
            self.assertNotIn(name,[p['label'] for p in pattern_proposals(confirmed_bars({'bars':rows}))])
            p=next(p for p in pattern_proposals(rows) if p['label']==name)
            self.assertEqual(p['lines'][0]['kind'],'marker')
            self.assertEqual(p['lines'][0]['points'][0]['time'],1004)
            self.assertFalse(p['visible'])
            rows[-2][1]=rows[-2][4]
            self.assertNotIn(name,[p['label'] for p in pattern_proposals(rows)])

    def test_fractal_requires_right_bar(self):
        rows=sample([(0,101),(4,108),(8,100),(10,103)])
        self.assertNotIn('顶分型',[p['label'] for p in pattern_proposals(rows[:5])])
        marks={p['label']:p['lines'][0]['points'][0]['time'] for p in pattern_proposals(rows)}
        self.assertEqual((marks['顶分型'],marks['底分型']),(1004,1008))

    def test_cup_roundness_handle_and_sharp_v(self):
        def labels(values):
            rows=[[1000+i,v,v+.1,v-.1,v,100] for i,v in enumerate(values)]
            return {p['label'] for p in pattern_proposals(rows)}
        lead=[94,95,96,97,98,99]
        bowl=lead+[90+10*((i-18)/18)**2 for i in range(37)]
        self.assertIn('杯形',labels(bowl))
        self.assertIn('杯柄形',labels(bowl+[99,98,99,101]))
        self.assertNotIn('杯柄形',labels(bowl+[99,92,99,101]))
        self.assertNotIn('杯形',labels(lead+[90+10*abs(i-18)/18 for i in range(37)]))

    def test_flat_and_invalidated(self):
        self.assertEqual(pattern_proposals(sample([(0,100),(40,100)])),[])
        rows=sample([(0,110),(4,98),(9,108),(14,98.3),(18,104),(23,93)])
        self.assertNotIn('W 底',[p['label'] for p in pattern_proposals(rows)])

