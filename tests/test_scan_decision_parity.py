"""Replay whole scan decisions, including per-rule evidence and public shortage errors."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch


def replay(native):
    from app import scan_engine as engine
    decisions=0
    original=getattr(engine,'_native_scan_rules',None)
    if native:
        assert original is not None
        class CountedRules:
            def __init__(self,*args):
                self.rules=original(*args)
                self.add=self.rules.add
            def check(self,*args):
                nonlocal decisions
                decisions+=1
                return self.rules.check(*args)
    def field(name,line=None,**extra):
        return dict(name=name,line=line,**extra)
    def prices(n,step):
        return [dict(time=i*step,open_time=i*step-2,close_time=(i+1)*step,confirmed=i%7!=4,
                     open=10.,low=9.,high=12.,close=[10.,10.,10.5,9.,11.][i%5],volume=10+i)
                for i in range(n)]
    base=prices(48,60)
    higher=prices(11,300)
    digest={}
    def run(key,data,plan,**opts):
        try:
            result=engine.evaluate(data,plan,'1m',**opts)
        except (ValueError,TypeError,KeyError) as e:
            result=dict(error=type(e).__name__,message=str(e),
                        shortage=[getattr(e,k,None) for k in ('period','needed','available')])
        digest[key]=hashlib.sha256(json.dumps(result,ensure_ascii=False,separators=(',',':')).encode()).hexdigest()
    data={'1m':base,'5m':higher}
    ops=sorted(engine.OPS)
    with patch('time.time',return_value=2511.125), patch.object(engine,'_native_scan_rules',CountedRules if native else None,create=True):
        for i,op in enumerate(ops):
            for mode in ('current','all','any','count','streak'):
                for offset in (0,2):
                    a=dict(left=field('PRICE','close',offset=offset),right=field('NUMBER',value=10),
                           op=op,offset=offset,temporal=mode,window=3,min_count=1,max_count=2)
                    b=dict(left=field('SMA','main',params={'period':3}),right=field('PRICE','close',offset=1),
                           name='副周期条件',period='5m',op=ops[(i+2)%len(ops)])
                    for join in ('all','any'):
                        for strict in (True,False):
                            plan=dict(rules=[a,b],periods=['1m'],join=join,lookback=3,live=i%2==0)
                            run(str((op,mode,offset,join,strict)),data,plan,strict=strict,history_limit=48,
                                since=120 if i%2 else 2400)
        cross=dict(left=field('PRICE','close'),right=field('NUMBER',value=10),op='gte',period='5m')
        plan=dict(rules=[cross],periods=['1m'],lookback=4,live=False)
        for tag,subset in [('empty',[]),('all forming',[{**b,'confirmed':False} for b in base]),
                           ('large clock',[{**b,'time':10**40+i,'close_time':10**40+i+1} for i,b in enumerate(base)])]:
            run(tag,{'1m':subset,'5m':higher},plan,strict=False)
        for tag,candles in [('missing source',[]),('no confirmed source',[{**b,'confirmed':False} for b in higher])]:
            for strict in (True,False):
                run(tag+str(strict),{'1m':base,'5m':candles},plan,strict=strict)
        for epoch in (2**100,1e3):
            source=[{**b,'open_time':epoch+i*6,'time':epoch+i*6,'close_time':epoch+i*6+5} for i,b in enumerate(higher)]
            target=[{**b,'open_time':epoch+i,'time':epoch+i,'close_time':epoch+i+1,'confirmed':True} for i,b in enumerate(base)]
            for live in (True,False):
                run('clock'+str((epoch,live)),{'1m':target,'5m':source},{**plan,'live':live},history_limit=48)
        incomplete=[{k:v for k,v in b.items() if k!='confirmed'} for b in higher]
        run('missing future confirmation',{'1m':base[:1],'5m':incomplete},plan)
        all_up=[{**b,'confirmed':True,'close':100} for b in base]
        streak={**cross,'period':'1m','temporal':'streak','min_count':1,'max_count':100}
        run('truncated streak',{'1m':all_up},{**plan,'rules':[streak]},strict=True)
        for i,v in enumerate((2**64+1,-0.0,True)):
            wide=dict(left=field('NUMBER',value=v),right=field('NUMBER',value=v),op='eq',name=None)
            run('numeric'+str(i),data,{**plan,'rules':[wide]})
    if native:
        assert decisions>1000,decisions
    return digest


class ScanDecisionParity(unittest.TestCase):
    def test_complete_replay(self):
        from app.scan_engine import _native_scan_rules
        if _native_scan_rules is None:
            self.skipTest('native scan decisions disabled')
        root=Path(__file__).resolve().parents[1]
        def run(directory,native):
            env=dict(os.environ,NAS_MARKET_RUST_COMPARE=str(int(native)),NAS_MARKET_RUST_SMA=str(int(native)),
                     PYTHONPATH=os.pathsep.join((str(directory),os.environ.get('PYTHONPATH',''))))
            return json.loads(subprocess.check_output([sys.executable,__file__,str(int(native))],env=env,cwd=directory))
        reference=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:self.skipTest('requires frozen scanner decisions')
        old=run(reference,False)
        new=run(root,True)
        self.assertEqual(len(old),len(new))
        for key,digest in old.items():
            with self.subTest(case=key):
                self.assertEqual(new[key],digest)


if __name__=='__main__' and sys.argv[1:] in (['1'],['0']):
    print(json.dumps(replay(sys.argv[1]=='1')))
