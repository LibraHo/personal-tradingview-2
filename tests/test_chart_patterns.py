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

    def test_flat_and_invalidated(self):
        self.assertEqual(pattern_proposals(sample([(0,100),(40,100)])),[])
        rows=sample([(0,110),(4,98),(9,108),(14,98.3),(18,104),(23,93)])
        self.assertNotIn('W 底',[p['label'] for p in pattern_proposals(rows)])

