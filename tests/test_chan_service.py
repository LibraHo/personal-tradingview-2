"""Public chart, AI, read API and scanner share one closed-bar contract."""
from datetime import datetime
import json
from unittest import TestCase
from unittest.mock import patch
from zoneinfo import ZoneInfo
import nasmarket_scan_native as native
from app import market_analysis as market
from integrations.openclaw.chan.nas_chan import summary
from test_chan_scan import fixture
import test_scan_api


def rows():
    return [[x[k] for k in market.COLUMNS] for x in fixture()[:99]]


def frame(period, data):
    return dict(period=period, mode='regular', provider='replay', adjustment='none',
                bars=data, stale=False, has_more=False, expanded=True)


class ChanServiceTests(TestCase):
    def test_calendar_boundaries(self):
        for day in ('2026-03-06', '2026-03-09'):
            def eastern(t):
                return int(datetime.fromisoformat(day+'T'+t).replace(tzinfo=ZoneInfo('America/New_York')).timestamp())
            for p, start in [('120m','15:30'),('240m','13:30')]:
                self.assertFalse(native.chan_tail_closed(eastern(start),eastern('15:59'),p,True,True))
                self.assertTrue(native.chan_tail_closed(eastern(start),eastern('16:00'),p,True,True))
                self.assertFalse(native.chan_tail_closed(eastern(start),eastern('16:00'),p,True,True,False))
                self.assertTrue(native.chan_tail_closed(eastern(start),eastern('16:00'),p,True,True,True))
            self.assertFalse(native.chan_tail_closed(eastern('20:00'),eastern('20:01'),'120m',True,False,None,None,True))
            self.assertTrue(native.chan_tail_closed(eastern('20:00'),eastern('20:01'),'120m',True,False))
            start=eastern('23:30')
            self.assertFalse(native.chan_tail_closed(start,start+3600,'120m',True,False,None,'start',True))
            self.assertTrue(native.chan_tail_closed(start,start+7200,'120m',True,False,None,'start',True))
        def china(t):
            return int(datetime.fromisoformat('2026-04-08T'+t+'+08:00').timestamp())
        self.assertTrue(native.chan_tail_closed(china('09:30'),china('11:30'),'120m',False,True))
        self.assertFalse(native.chan_tail_closed(china('13:00'),china('14:59'),'120m',False,True))
        self.assertTrue(native.chan_tail_closed(china('13:00'),china('15:00'),'120m',False,True))
        for t in ('11:30','13:30','14:59'):
            self.assertFalse(native.chan_tail_closed(china('09:30'),china(t),'240m',False,True,None,'start'))
        self.assertTrue(native.chan_tail_closed(china('09:30'),china('15:00'),'240m',False,True))
        self.assertFalse(native.chan_tail_closed(china('13:00'),china('14:00'),'1w',False,True))

    def test_no_backfill_or_use_of_unclosed_tail(self):
        data = rows()
        for period in market.PERIODS:
            chart=market.Chart(symbol='US.SPY', period=period, chan_policy='strict')
            f=frame(period,data)
            f['tail_confirmed']=False
            with patch.object(market,'sample',return_value=frame(period,[])):
                a=market.stroke_analysis(chart,f,visual=True)['structure']
                f['tail_confirmed']=True
                b=market.stroke_analysis(chart,f,audit=True)
                c=market.stroke_analysis(chart,f,visual=True)['structure']
            self.assertEqual(a['as_of'], data[-2][0])
            self.assertEqual(c['as_of'], data[-1][0])
            self.assertEqual(c['key'],b['structure']['key'])
            self.assertEqual(c['analysis']['pens'],b['audit']['pens'])
            self.assertNotIn('三买',[p['kind'] for p in a['analysis']['signals']])
            self.assertEqual(c['analysis']['signals'][-1]['known_bar'],data[-1][0])
            self.assertEqual(c['analysis']['period'],period)

    def test_chart_key_accepts_same_review_and_rejects_revised_volume(self):
        chart = market.AnalysisRequest(symbol='US.SPY', period='1m')
        data = rows()
        sample = dict(frame('1m', data), tail_confirmed=True)
        with patch.object(market, 'sample', return_value=frame('1m', [])):
            view = market.stroke_analysis(chart, sample, visual=True)['structure']
            self.assertIn('pen_divergences', view)
            chart.structure_key = view['key']
            review = market.stroke_analysis(chart, sample)['structure']
            self.assertEqual(review['key'], chart.structure_key)
            data[-1][-1] += 1
            with self.assertRaises(market.HTTPException) as error:
                market.stroke_analysis(chart, sample)
            self.assertEqual(error.exception.status_code, 409)

    def test_indicator_snapshot_uses_the_same_explicit_close(self):
        chart = market.AnalysisRequest(symbol='US.SPY', period='1m', methods=['strokes'], indicators=['MACD'])
        data = [dict(bar, session='regular') for bar in fixture()[:100]]
        for closed in (False, True):
            data[-1]['confirmed'] = closed
            with patch.object(market, 'recent_bars', return_value={'bars':data}), \
                    patch.object(market, 'indicator_snapshot', return_value={}) as capture:
                sample = market.sample(chart, '1m', 100)
            self.assertEqual(len(capture.call_args.args[0]), 99 + int(closed))
            self.assertEqual(sample['tail_confirmed'],closed)

    def test_invalid_ohlcv_rejected_before_both_paths(self):
        for index, value in [(1, 2000), (4, 0), (5, -1)]:
            data = rows()
            data[1][index] = value
            with self.assertRaises(ValueError):
                native.chan_report(data, [], '1m', True, False, 0, True, True)

    def test_context_prefix_and_stale(self):
        data=rows()
        end=data[-1][0]
        hidden=data+[[end+60,200,200,200,200,None]]
        def ctx(r):
            return json.loads(native.chan_context(r,'1m',True,end,data[0][0],end))
        self.assertEqual(ctx(data),ctx(hidden))
        self.assertEqual(ctx(data)['status'],'observed')
        d=json.loads(native.chan_report(data,[],'1m',True,True,0))['analysis']
        self.assertFalse(d['capabilities']['signals'])
        self.assertEqual(d['signals'][-1]['state'],'stale')
        data[-1][0]+=60
        d=json.loads(native.chan_report(data,[],'1m',True,False,0))['analysis']
        self.assertEqual(d['signals'][-1]['state'],'unverified')
        self.assertFalse(d['capabilities']['signals'])

    def test_trend_never_overrides_overlapping_envelopes(self):
        prices=[20,6,9,7,15,12,16,13]
        r=[[i+1,v,v,v,v,None] for i,v in enumerate(prices)]
        h=[(i,2+i%2) for i in range(len(r))]
        d=json.loads(native.chan_report(r,h,'120m',True,False,len(h)))
        self.assertEqual(d['platforms'][-1]['relation'],'expansion')
        self.assertIn('扩张',d['trend'])

    def test_bearer_context_and_openclaw(self):
        api=test_scan_api.APITests()
        api.setUp()
        self.addCleanup(api.tearDown)
        data=rows()
        def sample(chart,period,limit,before=None):
            f=frame(period,[] if before else data)
            f['tail_confirmed']=True
            if period=='30m':f['provider']='other'
            return f
        q={'symbol':'US.SPY','period':'120m','context':'true'}
        with patch.object(market,'sample',side_effect=sample):
            response=api.client.get('/api/v1/chan',params=q,headers=api.headers(api.read))
            self.assertEqual(response.status_code,200,response.text[:300])
            result=response.json()
            d=summary(result)['analysis']
            self.assertEqual([x['status'] for x in d['multi_timeframe']],['observed','incompatible'])
            self.assertEqual(result['audit']['centers'],d['centers'])
            self.assertEqual(d['profile'],'locked-new-pen-v2')
            self.assertEqual(result['audit']['profile'],d['profile'])
            self.assertEqual(d['engine_version'],'nas-chan-2.0.0')

    def test_full_history_skips_unused_previews_but_preserves_partial_pages(self):
        # The last usable preview must survive an empty, failed or revised read.
        data = [[1700000000+60*i, 9, 10, 8, 9, 1] for i in range(639)]
        offsets = {r[0]:i for i,r in enumerate(data)}
        for limit, error, expected in [(639,None,[319,639]), (79,'issue',[79]),
                                        (159,'revision',[159]), (159,None,[159]), (319,'issue',[319])]:
            rendered = []
            def build(window):
                rendered.append(len(window))
                return []
            def older(before, count):
                end = offsets[before]
                if end <= 639-limit:
                    if error=='issue':
                        return dict(issue='unavailable')
                    if error=='revision':
                        return dict(series_revision=42)
                    return dict(bars=[],stale=False,has_more=False)
                start = max(639-limit,end-count)
                return dict(bars=data[start:end],stale=False,has_more=True,next_before=data[start][0])
            sample = dict(bars=data[-79:]+[None], stale=False, chan_full=True)
            result=native.analysis_adaptive_strokes(sample,older,build)
            self.assertEqual(rendered,expected)
            self.assertEqual(result['lookback']['counts'],[n for n in (79,159,319,639) if n<=limit])
            self.assertEqual(len(result['candles']),limit)
