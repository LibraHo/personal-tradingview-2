"""Replay pre/post-migration V2 analysis with exact ordered JSON and call traces.

The original checkout and its original native extension are run in a separate
process; only synthetic provider data is used.  Use --benchmark for a local
closed-frame comparison, not a live provider or model timing.
"""
import argparse
from copy import deepcopy
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
from types import SimpleNamespace
from unittest.mock import patch
from zoneinfo import ZoneInfo

ROOT=Path(__file__).resolve().parents[1]


def fixture(sign=1, minutes=1, size=100):
    turns=[12,6,11,7,10,8,14,12,16,9]
    values=[10]+[a+(b-a)*i/12 for a,b in zip(turns,turns[1:]) for i in range(12)]
    out=[]
    for n,v in enumerate(values[:size]):
        price=100+sign*v
        # preserve a mixture of ints, floats, missing volume and Unicode metadata
        if n%7==0 and float(price).is_integer():
            price=int(price)
        out.append([1704205800+60*minutes*n,price,price,price,price,None if n%13==0 else n+1])
    return out


def replay(source,benchmark):
    sys.path.insert(0,str(source))
    from app import market_analysis as m
    from fastapi import HTTPException
    os.environ['MARKET_INTERNAL_URL']='http://127.0.0.1:1'
    results={}

    def check(name,fn,trace=None):
        try: outcome=['ok',fn()]
        except HTTPException as exc: outcome=['http',exc.status_code,exc.detail]
        except Exception as exc: outcome=['error',type(exc).__name__,str(exc)]
        # Preserve field order and exact integer/float spelling, as in old review keys.
        payload=json.dumps([outcome,trace if trace is not None else []],ensure_ascii=False,default=str,allow_nan=True)
        results[name]=hashlib.sha256(payload.encode()).hexdigest()

    for symbol in ('US.SPY','SH.600000'):
        for period in m.PERIODS:
            for methods in (None,[],['strokes']):
                chart=SimpleNamespace(symbol=symbol,period=period,methods=methods)
                check(f'references:{symbol}:{period}:{methods}',lambda:(m.reference_periods(chart),m.comparison_periods(chart)))

    data=[dict(zip(m.COLUMNS,r),session='regular',confirmed=True) for r in fixture()]
    for expanded in (False,True):
        for mode in ('regular','all'):
            for period in ('1m','5m','1d'):
                for before in (None,1704205800):
                    calls=[]
                    def read(params):
                        calls.append(dict(params));return dict(bars=data,provider='中文源',adjustment='none',series_revision='rev-一',stale=False)
                    chart=m.AnalysisRequest(symbol='US.SPY',period='5m',mode=mode,expanded=expanded)
                    with patch.object(m,'read_analysis_bars',side_effect=read):
                        check(f'sample:{expanded}:{mode}:{period}:{before}',lambda:m.sample(chart,period,40,before),calls)

    for day in ('2026-03-06','2026-03-09','2026-11-02'):
        class Clock(datetime):
            @classmethod
            def now(cls,tz=None):return cls.fromisoformat(day+'T16:00:00').replace(tzinfo=ZoneInfo('America/New_York')).astimezone(tz)
        with patch.object(m,'datetime',Clock):
            for symbol in ('US.SPY','SH.600000'):
                for period in ('1m','120m','240m','1d'):
                    for done in (None,True,False):
                        bar=fixture()[0];bar[0]=int(Clock.now(timezone.utc).timestamp())-120
                        chart=m.Chart(symbol=symbol,period=period,mode='regular')
                        frame=dict(mode='regular',tail_confirmed=done,tail_label='start')
                        check(f'closed:{day}:{symbol}:{period}:{done}',lambda:m.closed_tail(chart,period,[bar],frame))

    for symbol in ('US.SPY','SH.600000'):
        for case in ('normal','stale','gap','duplicate','fractional','missing','malformed','invalid_ref','no_refs'):
            meta={'symbol':symbol,'period':'5m','references':['15m'] if case!='no_refs' else [],'expanded':False}
            if case=='invalid_ref':meta['references']=['1m']
            body=m.AnalysisRequest(**meta)
            calls=[]
            def read(chart,period,limit,before=None):
                calls.append((period,limit,before))
                rows=fixture(minutes=int(period[:-1]))[:limit]
                # use fixed RTH start before and after daylight-saving switch
                start=int(datetime(2026,3,9,9,30,tzinfo=ZoneInfo('America/New_York' if symbol.startswith('US.') else 'Asia/Shanghai')).timestamp())
                for i,row in enumerate(rows):row[0]=start+i*60*int(period[:-1])
                if case=='gap':rows[4][0]+=120
                if case=='duplicate':rows[4][0]=rows[3][0]
                if case=='fractional':rows[4][0]+=.75
                if case=='missing':rows=rows[:3]
                if case=='malformed':rows[4]=[rows[4][0]]
                return dict(period=period,bars=rows,stale=case=='stale',issue='缺失' if case=='missing' else None)
            with patch.object(m,'sample',side_effect=read):check(f'preflight:{symbol}:{case}',lambda:m.data_check(body),calls)

    for sign in (1,-1):
        for period in ('1m','5m','120m'):
            for policy in ('strict','balanced','early'):
                for closed in (False,True):
                    for variant in ('base','context','provider_mismatch','revision','stale'):
                        calls=[]
                        chart=m.AnalysisRequest(symbol='US.SPY',period=period,chan_policy=policy,expanded=True,adjustment='none',six=sign<0)
                        minutes=int(period[:-1]);rows=fixture(sign,minutes=minutes)
                        def base(data):return dict(bars=data,period=period,mode='regular',provider='离线源',adjustment='none',series_revision='修订一',stale=variant=='stale',expanded=True,tail_confirmed=closed,has_more=False)
                        primary=base(deepcopy(rows[-80:]));primary['expanded']=False
                        def sample(chart,p,limit,before=None):
                            calls.append((p,limit,before))
                            if before is not None:
                                if variant=='revision':return dict(series_revision='changed')
                                older=[r for r in rows if r[0]<before][-limit:]
                                f=base(older);f['next_before']=older[0][0] if older else None;f['has_more']=False;return f
                            f=base(fixture(sign,minutes=int(p[:-1])));f['period']=p
                            if variant=='provider_mismatch':f['provider']='不同源'
                            return f
                        with patch.object(m,'sample',side_effect=sample):
                            check(f'structure:{sign}:{period}:{policy}:{closed}:{variant}',lambda:m.stroke_analysis(chart,primary,visual=True,audit=True,context=variant in ('context','provider_mismatch')),calls)
    # Both per-method and default AI report frames use the same sealed-tail
    # policy; include snapshot/primary metadata and exact provider calls.
    from app.structure import ReportContext
    for methods in (None,[],['levels'],['strokes']):
        for primary in (True,False):
            for closed in (False,True):
                chart=m.AnalysisRequest(symbol='US.SPY',period='1m',methods=methods,expanded=True)
                calls=[]
                def read(chart,p,limit,before=None):
                    calls.append((p,limit,before))
                    return dict(period=p,mode='regular',provider='离线',adjustment='none',bars=[] if before else fixture(),stale=False,expanded=True,has_more=False,tail_confirmed=closed)
                ctx=ReportContext(m)
                def evaluate():
                    result=ctx.sample(chart,'1m' if primary else '5m',80)
                    return [result,ctx.primary,ctx.snapshot]
                with patch.object(m,'sample',side_effect=read):
                    check(f'report-context:{methods}:{primary}:{closed}',evaluate,calls)
    # Shared posted analysis dispatch, including exact review prompt and
    # conflict checks, without constructing a real model or SQLite session.
    from fastapi import FastAPI
    app=FastAPI();m.install(app,None)
    requests=[{}, {'methods':['strokes'],'chan_review':True}, {'structure_key':'a'*64},
              {'methods':['strokes','strokes']}, {'methods':['levels'],'watch_instruction':'测试'},
              {'drawing_focus':'levels'}, {'drawing_focus':'strokes','references':['5m']},
              {'drawing_focus':'strokes','references':['1m']}, {'preflight':True,'references':[]}]
    for no,opts in enumerate(requests):
        trace=[]
        body=m.AnalysisRequest(symbol='US.SPY',period='1m',**opts)
        def analyze(context,body,config):
            trace.append(['report',context.PROMPT,body.model_dump()])
            return {'analysis':'离线'}
        def read(chart,p,limit,before=None):
            trace.append(['sample',p,limit,before])
            return dict(period=p,mode='regular',provider='测试',adjustment='none',bars=[] if before else fixture(),stale=False,has_more=False,expanded=True,tail_confirmed=True)
        with patch.object(m,'sample',side_effect=read),patch.object(m,'analysis_report',side_effect=analyze):
            check(f'posted-analysis:{no}',lambda:app.state.analysis_handlers['sync'](body),trace)
    # Ensure actual old review key rejects a mismatched request, and invalid/no bar slices map to the same errors.
    chart=m.AnalysisRequest(symbol='US.SPY',period='1m',structure_key='0'*64)
    frame=dict(period='1m',mode='regular',bars=fixture(),stale=False,tail_confirmed=True,has_more=False)
    def empty(*_):return dict(bars=[],stale=False,has_more=False)
    with patch.object(m,'sample',side_effect=empty):
        check('wrong_review_key',lambda:m.stroke_analysis(chart,frame))
        check('no_bars',lambda:m.stroke_analysis(chart,dict(frame,bars=[])))
    out={'checks':results}
    if benchmark:
        chart=m.Chart(symbol='US.SPY',period='1m',chan_policy='strict')
        with patch.object(m,'sample',side_effect=empty):
            runs=[]
            for _ in range(7):
                start=time.perf_counter()
                for n in range(15):m.stroke_analysis(chart,frame,visual=True,audit=True)
                runs.append((time.perf_counter()-start)*1000/15)
        out['benchmark_ms']=statistics.median(runs)
    return out


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--baseline-source',type=Path)
    p.add_argument('--baseline-extension',type=Path,help='directory containing original nasmarket_scan_native.so')
    p.add_argument('--candidate-extension',type=Path,help='directory containing migrated nasmarket_scan_native.so')
    p.add_argument('--benchmark',action='store_true')
    p.add_argument('--replay-source',type=Path,help=argparse.SUPPRESS)
    args=p.parse_args()
    if args.replay_source:
        print(json.dumps(replay(args.replay_source,args.benchmark),ensure_ascii=False));return
    if not all((args.baseline_source,args.baseline_extension,args.candidate_extension)):
        p.error('baseline source and both native extension directories are required')
    def run(source,extension):
        env={**os.environ,'PYTHONPATH':str(extension.resolve())+os.pathsep+os.environ.get('PYTHONPATH','')}
        command=[sys.executable,str(Path(__file__).resolve()),'--replay-source',str(source.resolve())]
        if args.benchmark:command.append('--benchmark')
        return json.loads(subprocess.check_output(command,cwd=source,env=env))
    baseline=run(args.baseline_source,args.baseline_extension)
    candidate=run(ROOT,args.candidate_extension)
    a,b=baseline['checks'],candidate['checks']
    differences=[key for key in a.keys()|b.keys() if a.get(key)!=b.get(key)]
    if differences:raise SystemExit('different results: '+', '.join(sorted(differences)))
    print(json.dumps({'exact_checks':len(a),'prior_ms':baseline.get('benchmark_ms'),'native_ms':candidate.get('benchmark_ms')},ensure_ascii=False))


if __name__=='__main__':main()
