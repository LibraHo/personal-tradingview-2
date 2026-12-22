import sqlite3
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi import FastAPI
from fastapi.testclient import TestClient

from app import market_analysis
from app.agent_settings import install as install_settings
from app.api_management import token_db


class MarketAnalysisTests(unittest.TestCase):
    path = '/api/trade/market-analysis'
    chart = {'symbol': 'US.AAPL', 'period': '1m', 'mode': 'extended'}

    def test_qqq_last_regular_close_is_included_after_session(self):
        from datetime import datetime
        from zoneinfo import ZoneInfo
        end = int(datetime(2024, 5, 6, 16, tzinfo=ZoneInfo('America/New_York')).timestamp())
        bars = [[end-(79-i)*300, v, v+1, v-1, v, 100] for i in range(80)
                for v in [100+abs(i%12-6)]]
        frame = dict(bars=bars, period='5m', stale=False)
        chart = market_analysis.Chart(symbol='US.QQQ',period='5m',mode='regular')
        with patch.object(market_analysis,'sample',return_value=dict(bars=[],stale=False,has_more=False)):
            result=market_analysis.stroke_analysis(chart, frame)
        self.assertEqual(result['structure']['as_of'],end)
        self.assertEqual(result['structure']['close'],bars[-1][4])

    def setUp(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())
        path = str(Path(tmp) / 'market.sqlite3')
        sqlite3.connect(path).close()
        self.enterContext(patch.dict('os.environ', DB_PATH=path, OPENCLAW_BASE_URL='http://localhost',
                                     OPENCLAW_GATEWAY_TOKEN='test', OPENCLAW_AGENT_ID=''))
        app = FastAPI()
        install_settings(app, token_db)
        market_analysis.install(app, token_db)
        self.client = self.enterContext(TestClient(app))
        self.bars = self.enterContext(patch.object(market_analysis, 'recent_bars'))
        self.agent = self.enterContext(patch.object(market_analysis, 'complete', return_value='测试解读'))

    def test_report_gap_partial_fill_and_unfinished_bar(self):
        prices = [(10, 9), (14, 12), (14, 11), (15, 8)]
        bars = [dict(time=1700000000+i*60, open=h, high=h, low=l, close=l, volume=100, session='regular')
                for i, (h, l) in enumerate(prices)]
        self.bars.return_value = {'bars': bars, 'stale': False}
        response = self.client.post(self.path, json={**self.chart, 'references': []})
        self.assertEqual(response.status_code, 200, response.text)
        gap = self.agent.call_args.args[-1]['frames'][0]['price_gaps'][0]
        self.assertEqual(tuple(gap['remaining']), (10, 11))
        self.assertEqual(tuple(gap['original']), (10, 12))
        proof = response.json()['gap_evidence'][0]
        self.assertEqual(proof['count'], 3)
        self.assertEqual(proof['gaps'][0]['remaining'], [10, 11])

    def test_report_receives_same_pattern_as_drawing(self):
        from test_chart_patterns import sample
        rows=sample([(0,110),(4,98),(9,108),(14,98.3),(18,104),(22,110)])
        bars=[dict(zip(market_analysis.COLUMNS,r),session='regular') for r in rows+[[rows[-1][0]+60,*rows[-1][1:]]]]
        self.bars.return_value={'bars':bars,'stale':False}
        body={**self.chart,'references':[]}
        report=self.client.post(self.path,json=body)
        self.assertEqual(report.status_code,200,report.text)
        facts=self.agent.call_args.args[-1]['frames'][0]['patterns']
        preview=self.client.post(self.path,json={**body,'drawing_focus':'patterns'})
        self.assertEqual(preview.status_code,200,preview.text)
        self.assertEqual(facts,preview.json()['proposals'])
        self.assertTrue(any(p['label']=='W 底' and p['status']=='收盘突破颈线' for p in facts))

    def test_model_selects_bars_without_rule_prefilter(self):
        import json
        bars = [dict(time=1000+i,open=108-i,high=110-i+(0.2 if i==4 else 0),
                     low=106-i,close=107-i,volume=100,session='regular') for i in range(11)]
        self.bars.return_value={'bars':bars,'stale':False}
        body={**self.chart,'references':[],'drawing_focus':'ai_trend'}
        def run(ids):
            self.agent.return_value=json.dumps({'lines':[dict(side='resistance',indices=ids,reason='高点下移')]})
            return self.client.post(self.path,json=body)
        result=run([0,4,8])
        result.raise_for_status()
        payload=self.agent.call_args.args[-1]
        self.assertEqual(set(payload),{'bars','columns','symbol','period'})
        self.assertEqual(len(payload['bars']),10)
        p,=result.json()['proposals']
        self.assertEqual([a['price'] for a in p['anchors']],[110,106.2,102])
        self.assertEqual(p['lines'][0]['points'],[dict(time=1000,price=110),dict(time=1009,price=101)])
        for bad in ([0,4,10],[0,1,1],[4,1,6],[0,2,3.2],[0,1],[-1,2,3]):
            self.assertEqual(run(bad).status_code,502)
        self.agent.return_value='{"lines":[]}'
        self.assertEqual(self.client.post(self.path,json=body).json()['proposals'],[])

    def test_no_report_from_unclosed_candle(self):
        self.bars.return_value={'bars':[dict(time=int(time.time())+60,open=5,high=6,low=4,close=5,volume=100,session='regular')]}
        response=self.client.post(self.path,json=self.chart)
        self.assertEqual(response.status_code,503)
        self.agent.assert_not_called()

    def test_independent_review_is_blind_and_replay_is_bounded(self):
        self.bars.return_value = {'bars': [
            dict(time=100000+i*300, open=v, high=v+1, low=v-1, close=v,
                 volume=100, session='regular')
            for i in range(100) for v in [100+abs(i%16-8)]], 'stale': False}
        body = dict(self.chart, period='5m', references=[], methods=['strokes'], chan_review=True)
        self.agent.side_effect = ['{"pivots":[2,10],"replay":[12]}', '复核完成']
        response = self.client.post(self.path, json=body)
        response.raise_for_status()
        blind, final = self.agent.call_args_list
        self.assertEqual(set(blind.args[-1]), {'symbol', 'period', 'rows'})
        review = response.json()['review']
        self.assertEqual(final.args[-1]['independent_review'], review)
        self.assertTrue(all(i<=12 for i in review['replay'][0]['pivots']))
        self.assertEqual(review['model'], [2,10])
        self.agent.side_effect = ['{"pivots":[2,999]}', '普通报告']
        result = self.client.post(self.path, json=body).json()
        self.assertEqual(result['review']['status'], 'invalid')
        self.assertEqual(result['analysis'], '普通报告')

    def test_integrated_methods_and_supplement(self):
        self.bars.return_value={'bars':[dict(time=100000+i*300,open=v,high=v+1,low=v-1,close=v,volume=100,session='regular')
            for i in range(100) for v in [100+abs(i%16-8)]], 'stale':False}
        body=dict(self.chart, period='5m',references=['1m','1d'],methods=['levels'], indicators=['MACD'])
        headers={'X-Analysis-Archive':'a'*64}
        def submit():
            job=self.client.post(self.path+'/jobs',json=body,headers=headers).json()['id']
            for _ in range(1800):
                item=self.client.get(self.path+'/jobs/'+job).json()
                if item['state']!='running':break
                time.sleep(.01)
            self.assertEqual(item['state'],'done',item)
            return job,item['result']
        self.agent.return_value='NEED:30m'
        job,request=submit()
        self.assertEqual(request['supplement'],'30m')
        self.assertEqual(self.client.get(self.path+'/archive',headers=headers).json()['reports'],[])
        for frame in self.agent.call_args.args[-1]['frames']:
            self.assertTrue({'structure','patterns','price_gaps'}.isdisjoint(frame))
            self.assertIn('indicators',frame)
        body.update(methods=['strokes','patterns','levels','range','gaps','fibonacci'],expanded=True,supplemented=True)
        body['references'].append('30m')
        self.agent.return_value='综合报告'
        job,report=submit()
        self.assertEqual(self.agent.call_count,2)
        self.assertEqual(len(report['coverage']),4)
        self.assertEqual(len(report['gap_evidence']),4)
        self.assertEqual([x['query_kind'] for x in report['drawings']],['strokes','patterns','levels','range','fibonacci'])
        compact = self.agent.call_args.args[-1]['frames'][0]['structure']['analysis']
        full = report['drawings'][0]['structure']['analysis']
        self.assertEqual(compact['profile'], 'locked-new-pen-v2')
        self.assertEqual(compact['profile'], full['profile'])
        self.assertEqual(compact['engine_version'], full['engine_version'])
        for key, limit in [('pens',6), ('segments',3), ('centers',3), ('divergences',3), ('signals',5)]:
            self.assertEqual(compact[key], full[key][-limit:])
            self.assertEqual(compact['offsets'][key], max(0,len(full[key])-limit))
        self.assertIn('fractals',full)
        self.assertNotIn('fractals',compact)
        stored=self.client.get(self.path+'/archive/'+job,headers=headers).json()
        self.assertEqual(stored['drawings'],report['drawings'])
        self.assertEqual(stored['methods'],body['methods'])

    def test_archived_job_survives_server_restart_and_is_scoped(self):
        # Last candle is still open. Supply one closed candle for the archive path.
        self.bars.return_value={'bars':[dict(time=t,open=5,high=6,low=4,close=5,volume=100,session='regular') for t in (1,61)]}
        headers={'X-Analysis-Archive':'a'*64}
        job=self.client.post(self.path+'/jobs',json=self.chart,headers=headers).json()['id']
        for _ in range(150):
            result=self.client.get(self.path+'/jobs/'+job).json()
            if result['state']!='running':break
            time.sleep(.01)
        self.assertEqual(result['state'],'done')
        self.assertNotIn('fibonacci',result['result'])
        self.assertNotIn('fibonacci',self.agent.call_args.args[-1])
        restarted=FastAPI()
        market_analysis.install(restarted,token_db)
        with TestClient(restarted) as client:
            history=client.get(self.path+'/archive',headers=headers).json()['reports']
            self.assertEqual(history[0]['id'],job)
            self.assertGreaterEqual(history[0]['completed'],history[0]['started'])
            detail=self.path+'/archive/'+job
            self.assertEqual(client.get(detail,headers=headers).json(),result['result'])
            self.assertEqual(client.get(detail,headers={'X-Analysis-Archive':'b'*64}).status_code,404)
            self.assertEqual(client.get(self.path+'/archive').status_code,422)

    def test_effective_settings_gate_both_operations(self):
        options = self.client.get(self.path, params=self.chart).json()
        self.assertTrue(options['enabled'])
        self.assertEqual(options['defaults'], ['60m', '1d'])
        self.client.put('/api/trade/agent-settings', json={'provider':'local'}).raise_for_status()
        self.assertFalse(self.client.get(self.path, params=self.chart).json()['enabled'])
        self.assertEqual(self.client.post(self.path, json=self.chart).status_code, 409)
        self.bars.assert_not_called()
        self.agent.assert_not_called()

    def test_defaults_follow_market_and_period(self):
        for symbol, period, defaults in [
                ('US.AAPL', '60m', ['1d', '1w']), ('SH.600519', '240m', ['1w', '1mo']),
                ('US.AAPL', '1d', ['1w', '1mo']), ('US.AAPL', '1w', ['1mo']),
                ('US.AAPL', '1mo', [])]:
            with self.subTest(symbol=symbol, period=period):
                options = self.client.get(self.path, params=dict(symbol=symbol, period=period)).json()
                self.assertEqual(options['defaults'], defaults)

    def test_payload_and_partial_coverage(self):
        def fetch(symbol, period, mode, limit):
            if period == '1d':
                raise OSError('offline')
            rows = [dict(time=i, open=100, high=102, low=99, close=101, volume=i*10,
                         session='overnight' if i==100 else 'regular') for i in range(101)]
            return {'bars': rows, 'stale': period == '60m'}
        self.bars.side_effect = fetch
        response = self.client.post(self.path, json=self.chart)
        response.raise_for_status()
        context = self.agent.call_args.args[-1]
        self.assertEqual(context['columns'], ('time','open','high','low','close','volume'))
        primary, hour, daily = context['frames']
        self.assertEqual(primary['bars'][-1], [99,100,102,99,101,990])
        self.assertEqual(hour['mode'], 'extended')
        self.assertEqual(daily['mode'], 'regular')
        self.assertEqual(daily['bars'], [])
        coverage = response.json()['coverage']
        self.assertEqual([f['count'] for f in coverage], [79,39,0])
        self.assertTrue(coverage[1]['stale'])
        self.assertTrue(coverage[2]['issue'])
        self.assertEqual(coverage[0]['last'], 99)

    def test_only_selected_indicators_reach_agent(self):
        self.bars.return_value = {'bars': [
            dict(time=i, open=i, high=i+1, low=i-1, close=i, volume=50, session='regular')
            for i in range(1, 31)]}
        response = self.client.post(self.path, json={**self.chart, 'indicators':['SMA'], 'references':[]})
        response.raise_for_status()
        frame = self.agent.call_args.args[-1]['frames'][0]
        self.assertEqual(set(frame['indicators']), {'SMA'})
        self.assertEqual(frame['indicators']['SMA']['lines']['MA5'], [26,27,28])
        self.assertEqual(response.json()['indicators'], ['SMA'])

    def test_stroke_preflight_leaves_short_chains_to_adaptive_lookback(self):
        body = {**self.chart, 'symbol':'US.QQQ', 'period':'30m', 'mode':'all',
                'drawing_focus':'strokes', 'expanded':True, 'preflight':True, 'references':[]}
        bars = [dict(time=1700000000+i*1800, open=100+i, close=100+i,
                     high=101+i, low=99+i, volume=100, session='regular') for i in range(240)]
        self.bars.return_value = dict(bars=bars, series_revision='raw')
        def check():
            response = self.client.post(self.path,json=body)
            response.raise_for_status()
            return response.json()
        result = check()
        self.assertEqual(result['counts'], {'30m':240})
        self.assertEqual(result['issues'], [])
        self.bars.return_value['stale'] = True
        self.assertIn('30m · 行情缓存过期',check()['issues'])
        self.agent.assert_not_called()

    def test_stroke_request_prepends_history_to_the_original_snapshot(self):
        def bar(i):
            price = 100 + abs(i % 12 - 6)
            return dict(time=i, open=price, close=price, high=price+1, low=price-1,
                        volume=100, session='regular')
        self.bars.return_value = {'bars':[bar(i) for i in range(101,181)], 'series_revision':'raw'}
        pages = [
            {'bars': [], 'next_before':100, 'has_more':True},
            {'bars':[bar(i) for i in range(20,100)], 'next_before':20, 'has_more':False}
        ]
        for page in pages:
            page['series_revision'] = 'raw'
        with patch.object(market_analysis, 'closed_tail', return_value=False), patch.object(market_analysis, 'read_analysis_bars', side_effect=pages) as older:
            response = self.client.post(self.path, json={**self.chart,'drawing_focus':'strokes','adjustment':'none'})
        response.raise_for_status()
        result = response.json()
        self.assertEqual(result['lookback'], {'status':'exhausted', 'counts':[79,159]})
        self.assertEqual([row[0] for row in result['candles']], list(range(20,100))+list(range(101,180)))
        lines = result['proposals'][0]['lines']
        self.assertGreater(len(lines), 6)
        structure = result['structure']
        ends = [lines[0]['points'][0], *(line['points'][1] for line in lines)]
        self.assertEqual([[p['time'], p['price']] for p in ends], structure['strokes'])
        self.assertTrue(structure['platforms'])
        for z in structure['platforms']:
            self.assertFalse(z['clipped'])
            self.assertEqual(ends[z['start']]['time'], z['origin_time'])
            prices = [p['price'] for p in ends[z['start']:z['end']+1]]
            self.assertEqual((min(prices), max(prices)), (z['range_low'], z['range_high']))
        self.bars.assert_called_once_with('US.AAPL','1m','extended',80,adjustment='none')
        self.assertEqual([c.args[0] for c in older.call_args_list], [
            dict(symbol='US.AAPL',period='1m',mode='extended',before=t,limit=80,adjustment='none')
            for t in (101,100)])
        self.agent.assert_not_called()

    def test_watch_draft_validates_model_and_uses_chart_scope(self):
        import json
        body = {**self.chart, 'watch_instruction':'收盘价上穿 20'}
        rule = {'left':{'name':'PRICE','line':'close'}, 'op':'cross_above', 'right':{'name':'NUMBER','value':20}}
        draft = {'name':'上穿 20', 'rules':[rule], 'scope':{'kind':'all'}}
        self.agent.return_value = json.dumps(draft)
        reply = self.client.post(self.path, json=body)
        reply.raise_for_status()
        self.assertEqual(reply.json()['scope'], {'kind':'symbols','market':'US','symbols':['US.AAPL']})
        self.assertEqual(reply.json()['periods'], ['1m'])
        rule['op'] = 'invalid'
        self.agent.return_value = json.dumps(draft)
        self.assertEqual(self.client.post(self.path, json=body).status_code, 422)
        self.bars.assert_not_called()

    def test_primary_required_and_references_validated(self):
        chart = dict(symbol='SH.600519', period='1d', mode='all')
        for refs in [['1d'], ['5m'], ['1w','1w']]:
            self.assertEqual(self.client.post(self.path,json={**chart,'references':refs}).status_code,422)
        self.bars.assert_not_called()
        self.bars.return_value = {'bars': []}
        self.assertEqual(self.client.post(self.path,json={**chart,'references':[]}).status_code,503)
        self.bars.assert_called_once_with('SH.600519','1d','regular',80)
        self.agent.assert_not_called()
