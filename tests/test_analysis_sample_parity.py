"""Replay chart analysis sampling without a market-data or agent connection."""
import importlib
import unittest
from types import SimpleNamespace
from unittest.mock import patch
from fastapi import HTTPException

from app import market_analysis
from test_order_preview_parity import legacy


class AnalysisSampleParity(unittest.TestCase):
    def test_reader_dispatch_and_transport(self):
        import os
        from io import BytesIO
        original = importlib.import_module(legacy().__package__ + '.market_analysis')

        def remote(module, params):
            stream = BytesIO(b'{"bars":[],"has_more":false}')
            with patch.object(module, 'local_bar_reader', None), \
                 patch.object(module.request, 'urlopen', return_value=stream) as send:
                payload = module.read_analysis_bars(params)
                self.assertTrue(stream.closed)
                send.assert_called_once()
                return payload, send.call_args

        with patch.dict(os.environ, {'MARKET_INTERNAL_URL': 'http://fixture/market///'}):
            for cursor in ({}, {'before': 0}, {'before': 12345}):
                params = dict(symbol='HK.00700', period='5m', label='中文 + &', **cursor)
                self.assertEqual(remote(original, params), remote(market_analysis, params))
        with patch.object(market_analysis, 'local_bar_reader') as read, \
             patch.object(market_analysis.request, 'urlopen') as send:
            self.assertIs(market_analysis.read_analysis_bars(params), read.return_value)
            read.assert_called_once_with(params)
            read.side_effect = OSError('offline')
            with self.assertRaisesRegex(OSError, 'offline'):
                market_analysis.read_analysis_bars(params)
            send.assert_not_called()

    def test_market_modes_periods_paging_and_errors(self):
        original = importlib.import_module(legacy().__package__ + '.market_analysis')
        hits = []
        bars = [dict(time=i,open=1+i,high=3+i,low=0,close=2.5,volume=None if i%3==1 else 50,
                     session=('regular','pre','overnight','post')[i%4]) for i in range(26)]
        bars[9]['close'] = float('nan')
        bars[10]['volume'] = 'missing'

        def replay(module, chart, period, limit, before, payload):
            hits.clear()
            def read(params):
                hits.append(dict(params))
                if isinstance(payload, Exception):
                    raise payload
                return payload
            with patch.object(module,'read_analysis_bars',read):
                try:
                    result = module.sample(chart,period,limit,before)
                except Exception as error:
                    result = (type(error).__name__, str(error))
            return result,hits[:]

        for symbol in ('US.SPY','SH.600000'):
            for period in original.PERIODS:
                for mode in ('regular','extended','all'):
                    for names in ([],['SMA','SMA','RSI'],['CHIEF_RESONANCE_PANE']):
                        chart = SimpleNamespace(symbol=symbol, period=period, mode=mode, indicators=names, adjustment='qfq')
                        self.assertEqual(original.reference_periods(chart),market_analysis.reference_periods(chart))
                        for limit,before in [(18,None),(7,100),(0,100)]:
                            data = {'bars':bars,'has_more':False,'adjustment':'none','next_before':19,
                                    'series_revision':'test','stale':'fixture','provider':'replay'}
                            args = chart,period,limit,before,data
                            with self.subTest(symbol=symbol,period=period,mode=mode,names=names,limit=limit):
                                self.assertEqual(replay(original,*args),replay(market_analysis,*args))
        chart = SimpleNamespace(symbol='US.TEST',period='5m',mode='regular',adjustment=None)
        for data in [OSError('read'), HTTPException(403,'denied'), {}, {'bars':[]}, {'bars':[],'has_more':True},
                     {'bars':[bars[0],{}]}, {'bars':[dict(bars[0],time=2**1100)]}, {'bars':None}]:
            args = chart,'5m',40,None,data
            self.assertEqual(replay(original,*args),replay(market_analysis,*args))

    def test_sync_report_job_dispatch_and_draft_validation(self):
        from contextlib import ExitStack, nullcontext
        from datetime import datetime
        import copy
        import json
        from fastapi import FastAPI
        original = importlib.import_module(legacy().__package__ + '.market_analysis')
        class Clock(datetime):
            @classmethod
            def now(cls, zone=None):
                return cls.fromtimestamp(1700000000,zone)

        def run(module, scenario):
            events = []
            def active(_):
                events.append('config')
                return ('local' if scenario=='disabled' else 'openclaw','fixture','unused','')
            def frame(chart,period,limit,before=None):
                events.append(('frame',period,limit,before))
                bars=[[111,1,2,0.5,1.5,100],[112,1,2,0.5,1.5,100]]
                return dict(period=period,mode=chart.mode,bars=[] if scenario=='empty' else bars,
                            stale=period=='1d',issue='sample')
            def ask(url,token,agent,prompt,facts):
                events.append(('ask',agent,prompt,copy.deepcopy(facts)))
                if scenario.startswith('watch'):
                    number={'name':'NUMBER','value':2}
                    if scenario=='watch-missing': number.pop('value')
                    rule={'left':{'name':'PRICE','line':'close'},'op':'cross_above','right':number}
                    return 'bad' if scenario=='watch-invalid' else '```json\n'+json.dumps({'name':'离线草稿','rules':[rule]})+'\n```'
                return 'fixture report'
            def drawings(context, focus, generate, extension):
                events.append(('drawing',focus,extension))
                return generate('draw',context)
            def strokes(frame, more):
                events.append(('strokes',frame['period']))
                return more(77,13)
            body = module.AnalysisRequest(symbol='SH.600000' if scenario=='cn' else 'US.SPY',
                  period='5m',mode='all',watch_instruction='close' if scenario.startswith('watch') else None,
                  references={'custom':['1d','60m'], 'repeat':['1d','1d'], 'lower':['1m'], 'none':[]}.get(scenario),
                  indicators=['SMA'], drawing_focus=scenario if scenario in ('levels','strokes') else None)
            with ExitStack() as stack:
                for name,value in [('active_config',active),('transaction',lambda _:nullcontext(None)),('sample',frame),
                                   ('datetime',Clock),('complete',ask),('drawing_proposals',drawings),('adaptive_strokes',strokes),
                                   ('confirmed_bars',lambda f:f['bars']),('pattern_proposals',lambda b:['ok'])]:
                    stack.enter_context(patch.object(module,name,value))
                app=FastAPI()
                module.install(app,lambda:None)
                endpoint=next(r.endpoint for r in app.routes if getattr(r,'path',None)=='/api/trade/market-analysis' and 'POST' in r.methods)
                try:
                    result=endpoint(body)
                except HTTPException as error:
                    result=error.status_code,error.detail
            return result,events
        for scenario in ('default','custom','repeat','lower','none','disabled','empty','cn','strokes','levels',
                         'watch-valid','watch-invalid','watch-missing'):
            with self.subTest(scenario=scenario):
                expected,prior=run(original,scenario)
                result,events=run(market_analysis,scenario)
                if scenario=='strokes':
                    self.assertEqual(events,[('frame','5m',80,None),('frame','5m',77,111)])
                    self.assertEqual(result['lookback'],{'status':'unavailable','counts':[2]})
                    self.assertEqual(result['structure']['candidates'],[])
                    self.assertEqual(result['proposals'],[])
                    continue
                if scenario.startswith('watch'):
                    lines=events[-1][-1]['lines']
                    self.assertIn('快线',lines.pop('SUPER_CHIEF'))
                    codes = ['B1','B2','B2S','B3','S1','S2','S2S','S3']
                    self.assertEqual(lines.pop('CHANLUN'), codes + [key+'_LOCKED' for key in codes] + ['DIV_TOP_LOCKED', 'DIV_BOTTOM_LOCKED', 'TREND_TOP_LOCKED', 'TREND_BOTTOM_LOCKED', 'RANGE_TOP_LOCKED', 'RANGE_BOTTOM_LOCKED'])
                    ask, agent, prompt, facts = events[-1]
                    original_prompt = prior[-1][2]
                    self.assertEqual(prompt, original_prompt + '缠论条件 CHANLUN 原代码代表有效候选。用户明确要求结构锁定时才使用目录中带 _LOCKED 后缀的线，值为 1 只在首次确认的收盘 K 线出现。缠论顶背驰、底背驰分别用 DIV_TOP_LOCKED、DIV_BOTTOM_LOCKED，限定趋势或盘整时将 DIV 换成 TREND 或 RANGE。缠论背驰不等于 MACD 背离，仅收盘锁定，live=false，使用 gte 和常数 1。')
                    events[-1] = (ask, agent, original_prompt, facts)
                elif scenario in ('default','custom','none','cn'):
                    self.assertEqual(events.pop(2),('frame','5m',77,111))
                    frames=events[-1][-1]['frames']
                    full = result.pop('structure')
                    summary = frames[0]['structure']
                    # Preserve every legacy field. The model receives a bounded
                    # view, while the report retains the original chart evidence.
                    analysis = full.pop('analysis')
                    compact = summary.pop('analysis')
                    self.assertEqual(full, summary)
                    self.assertEqual(analysis['fractals'], [])
                    self.assertEqual(analysis['levels'], [])
                    self.assertEqual(compact.pop('last_center_by_level'), {})
                    self.assertEqual(compact.pop('offsets'), dict(pens=0,segments=0,centers=0,divergences=0,signals=0))
                    self.assertEqual(compact, {k:v for k,v in analysis.items() if k not in ('fractals','levels','suggested_periods')})
                    self.assertEqual(result.pop('gap_evidence'),[
                        {'period':f['period'],'count':2,'gaps':[]} for f in frames])
                    for frame in frames:
                        self.assertEqual(frame.pop('structure')['candidates'],[])
                        self.assertEqual(frame.pop('price_gaps'),[])
                    self.assertIn('缠论',events[-1][2])
                    self.assertIn('缺口',events[-1][2])
                    self.assertEqual(events[-1][:2],prior[-1][:2])
                    self.assertEqual(events[-1][3],prior[-1][3])
                    events.pop()
                    prior.pop()
                self.assertEqual(result,expected)
                self.assertEqual(events,prior)
