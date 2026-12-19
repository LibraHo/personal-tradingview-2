#!/usr/bin/env python3
"""Causal Chan structural study, educational bounded profile."""
import argparse,csv,json,math
from dataclasses import dataclass,asdict,replace
from datetime import datetime,timedelta,timezone
from pathlib import Path
from zoneinfo import ZoneInfo,ZoneInfoNotFoundError

UTC=timezone.utc
MIN=timedelta(minutes=1)

def dt(s, tz):
    t=datetime.fromisoformat(s.strip().replace('Z','+00:00'))
    if t.tzinfo is None:
        if tz is None: raise ValueError('naive timestamp: specify --source-tz')
        a=t.replace(tzinfo=tz,fold=0); b=t.replace(tzinfo=tz,fold=1)
        if a.utcoffset()!=b.utcoffset(): raise ValueError('ambiguous/nonexistent local time; provide offset')
        t=a
    return t.astimezone(UTC)

@dataclass
class Bar:
    time:datetime
    end:datetime
    o:float
    h:float
    l:float
    c:float

@dataclass
class Block:
    l:float; h:float; left:int; right:int; lo:int; hi:int; known:int

def read(path,tz,role):
    out=[]
    with open(path,encoding='utf-8-sig',newline='') as f:
        rdr=csv.DictReader(f); hdr=rdr.fieldnames or []
        needed={'timestamp','open','high','low','close'}
        if not needed.issubset(hdr) or len(hdr)!=len(set(hdr)):
            raise ValueError('required unique headers: timestamp,open,high,low,close')
        for n,row in enumerate(rdr,2):
            try:
                if None in row: raise ValueError('extra CSV fields')
                t=dt(row['timestamp'],tz)-(MIN if role=='close' else timedelta())
                if t.second or t.microsecond: raise ValueError('not aligned to minute')
                o,h,l,c=(float(row[k]) for k in ['open','high','low','close'])
                if not all(math.isfinite(v) for v in [o,h,l,c]) or not l<=min(o,c)<=max(o,c)<=h:
                    raise ValueError('non-finite/invalid OHLC')
                if row.get('volume') not in (None,''):
                    v=float(row['volume'])
                    if not math.isfinite(v) or v<0: raise ValueError('invalid volume')
                if out and t<=out[-1].time: raise ValueError('timestamps must increase strictly (no duplicates)')
                out.append(Bar(t,t+MIN,o,h,l,c))
            except (TypeError,ValueError) as e: raise ValueError(f'CSV line {n}: {e}') from e
    if not out: raise ValueError('empty input')
    return out

def aggregate(bars,n,tz,anchor):
    groups={}
    for b in bars:
        t=b.time.astimezone(tz); m=t.hour*60+t.minute-anchor
        start=b.time-(m%n)*MIN
        if start.astimezone(tz).date()!=t.date(): continue
        groups.setdefault(start,[]).append(b)
    out=[]; bad=0
    for s,g in groups.items():
        if len(g)!=n or any(b.time!=s+i*MIN for i,b in enumerate(g)):
            bad+=1; continue
        out.append(Bar(s,g[-1].end,g[0].o,max(b.h for b in g),min(b.l for b in g),g[-1].c))
    return out,bad

def inside(a,b): return (a.l<=b.l and a.h>=b.h) or (b.l<=a.l and b.h>=a.h)
def overlap(a,b): return max(a.l,b.l)<=min(a.h,b.h)
def push(stack,b,seed=0):
    if not stack or not inside(stack[-1],b):
        stack.append(b); return
    a=stack[-1]
    if len(stack)>1: d=1 if a.h>stack[-2].h else -1
    else: d=seed
    if d==0:
        # First run has no known direction. Preserve its envelope deterministically.
        hi=max(a.h,b.h); lo=min(a.l,b.l)
    else:
        fn=max if d>0 else min; hi=fn(a.h,b.h); lo=fn(a.l,b.l)
    stack[-1]=Block(lo,hi,a.left,b.right,b.lo if lo!=a.l else a.lo,b.hi if hi!=a.h else a.hi,b.known)

def fractal(a,b,c):
    if b.h>max(a.h,c.h) and b.l>max(a.l,c.l): return 1
    if b.h<min(a.h,c.h) and b.l<min(a.l,c.l): return -1
    return 0

def fx_done(stack,k):
    if len(stack)<4: return None
    a,b,c=stack[-4:-1]; d=fractal(a,b,c)
    if not d: return None
    return dict(sign=d,price=b.h if d>0 else b.l,event=b.hi if d>0 else b.lo,
                known=k,norm=len(stack)-3,left=b.left,right=b.right)

def add_pivot(piv,f,mode):
    if not piv: piv.append(f); return
    a=piv[-1]
    if f['sign']==a['sign']:
        if f['sign']*(f['price']-a['price'])>0: piv[-1]=f
        return
    gap=f['norm']-a['norm']; raw=f['event']-a['event']+1
    if gap<(4 if mode=='old' else 3) or raw<5: return
    if f['sign']*(f['price']-a['price'])>0: piv.append(f)

def edge(a,b,k):
    return dict(start=a['event'],event=b['event'],p0=a['price'],p1=b['price'],
                sign=b['sign'],known=k,l=min(a['price'],b['price']),h=max(a['price'],b['price']))

def feat(p,i):
    return Block(p['l'],p['h'],i,i,i,i,p['known'])

def next_segment(pens,s):
    if len(pens)-s<3: return None,None
    if max(p['l'] for p in pens[s:s+3])>min(p['h'] for p in pens[s:s+3]):
        return None,dict(state='insufficient',reason='no_three_pen_overlap',start=s)
    d=pens[s]['sign']; primary=[]; reverse=[]; pending=None
    for i in range(s+1,len(pens)):
        p=pens[i]
        if pending:
            j,found=pending
            if d*(p['p1']-pens[j]['p0'])>0:
                pending=None; reverse=[]
            elif i>j and p['sign']==d:
                n=len(reverse); push(reverse,feat(p,i),seed=-d)
                if len(reverse)>n and len(reverse)>=3 and fractal(*reverse[-3:])==-d:
                    return (j, i, 'gap_opposite_fractal',found),None
        if p['sign']==-d:
            n=len(primary);push(primary,feat(p,i),seed=d)
            if not pending and len(primary)>n and len(primary)>=3 and fractal(*primary[-3:])==d:
                a,b,c=primary[-3:]; j=b.hi if d>0 else b.lo
                if j-s<3: continue
                if overlap(a,b): return (j,i,'no_gap',i),None
                pending=(j,i); reverse=[]
                for t in range(j+1,i+1):
                    if pens[t]['sign']!=d: continue
                    n=len(reverse);push(reverse,feat(pens[t],t),seed=-d)
                    if len(reverse)>n and len(reverse)>=3 and fractal(*reverse[-3:])==-d:
                        return (j,i,'gap_opposite_fractal',i),None
    if pending:
        j,i=pending
        return None,dict(state='candidate',reason='feature_gap_wait_opposite',event=pens[j]['start'],known=pens[i]['known'])
    return None,dict(state='insufficient',reason='no_confirmed_feature_fractal',start=s)

def ema_macd(bars):
    if not bars:return []
    a=b=bars[0].c; s=0.;out=[]
    for q in bars:
        a+=(q.c-a)*2/13; b+=(q.c-b)*2/27; dif=a-b; s+=(dif-s)*2/10
        out.append(dif-s)
    return out

def study(bars,mode):
    st=[];fs=[];piv=[];pens=[]; segments=[]; idx=0; tail=None
    for i,b in enumerate(bars):
        n=len(st);push(st,Block(b.l,b.h,i,i,i,i,i))
        if len(st)==n: continue
        f=fx_done(st,i)
        if not f:continue
        fs.append(f);n=len(piv);add_pivot(piv,f,mode)
        if len(piv)>n and len(piv)>=3:
            p=edge(piv[-3],piv[-2],i)
            pens.append(p)
            while True:
                result,tail=next_segment(pens,idx)
                if not result:break
                j,k,how,found=result
                a=pens[idx]; q=pens[j]; seg=pens[idx:j]
                segments.append(dict(start=a['start'],event=q['start'],known=pens[k]['known'],
                    feature_known=pens[found]['known'],sign=a['sign'],p0=a['p0'],p1=q['p0'],
                    l=min(x['l'] for x in seg),h=max(x['h'] for x in seg),case=how,
                    first_pen=idx,last_pen=j-1))
                idx=j
    hist=ema_macd(bars)
    lenses={key: structures(edges,hist) for key,edges in [('pen_proxy',pens),('segment_proxy',segments)]}
    generic=[]
    for d in (-1,1):
        side=[f for f in fs if f['sign']==d]
        for a,b in zip(side,side[1:]):
            i=a['event'];j=b['event']
            if i>=129 and d*(b['price']-a['price'])>0 and d*hist[j]<d*hist[i]:
                generic.append(dict(sign=d,event=j,known=b['known'],comparison_event=i,state='confirmed',classifier='oscillator_peak_only'))
    return dict(standard_bars=[asdict(x) for x in st],fractals=fs,pens=pens,segments=segments,
       pen_tail=edge(piv[-2],piv[-1],piv[-1]['known']) if len(piv)>1 else None,
       segment_tail=tail,oscillator_divergences=generic,lenses=lenses)

def structures(edges,hist):
    centers=[]; divs=[]; points=[]; relations=[]; c=None; pending=None; i=0; ones={}; 
    while i<len(edges):
        e=edges[i]
        for side,(k,first) in list(ones.items()):
            if i==k+2 and e['sign']==-side:
                holds=side*(e['p1']-first['p1'])>0
                points.append(dict(type='B2' if side>0 else 'S2',state='confirmed' if holds else 'candidate',event=e['event'],known=e['known'],
                    reason='first_pullback_holds' if holds else 'weak_variant_needs_extra_evidence'))
            if i>=k+2: del ones[side]
        if c is None:
            if i<2: i+=1;continue
            if centers and i-2<=centers[-1].get('exit_index',10**20):i+=1;continue
            group=edges[i-2:i+1]
            zd=max(q['l'] for q in group); zg=min(q['h'] for q in group)
            if zd<zg:
                c=dict(zd=zd,zg=zg,dd=min(q['l'] for q in group),gg=max(q['h'] for q in group),
                       start=group[0]['start'],event=e['event'],known=e['known'],first_index=i-2,last_index=i,
                       updates=[],state='confirmed')
                if centers:
                    prev=centers[-1]
                    r='expansion_proxy' if max(c['dd'],prev['dd'])<=min(c['gg'],prev['gg']) else 'new_center_proxy'
                    direction=1 if c['dd']>prev['gg'] else -1 if c['gg']<prev['dd'] else 0
                    relations.append(dict(kind=r,sign=direction,event=e['event'],known=e['known'],left=len(centers)-1,right=len(centers)))
                centers.append(c);pending=None
            i+=1;continue
        if pending is not None:
            k,side=pending
            if e['sign']==-side:
                hold=e['l']>c['zg'] if side>0 else e['h']<c['zd']
                if hold:
                    c['exit_index']=k;c['exit_known']=e['known']
                    points.append(dict(type='B3' if side>0 else 'S3',state='confirmed',event=e['event'],known=e['known'],center=len(centers)-1))
                    c=None;pending=None
                    # Confirming pullback may start the next search; do not skip it.
                    continue
                pending=None
        if e['p1']>c['zg'] or e['p1']<c['zd']:
            side=1 if e['p1']>c['zg'] else -1
            if e['sign']==side and pending is None:
                pending=(i,side)
                trend=bool(relations and relations[-1]['right']==len(centers)-1 and relations[-1]['sign']==side)
                if trend:
                    a0=centers[-2]['last_index']+1
                else:a0=c['first_index']-1
                a1=c['first_index']
                eligible=[edges[x] for x in range(max(a0,0),a1) if edges[x]['sign']==side]
                if eligible and (trend or len(centers)==1):
                    a=eligible[-1]
                    if min(a['start'],e['start'])>=129 and e['start']>a['event'] and side*(e['p1']-a['p1'])>0:
                        strength=lambda leg:sum(max(0,side*v) for v in hist[leg['start']+1:leg['event']+1])
                        b0,b1=strength(a),strength(e)
                        if b0>b1 and b0>0:
                            divs.append(dict(type='trend' if trend else 'consolidation',state='confirmed',event=e['event'],known=e['known'],
                                sign=side,comparison_event=a['event'],prior_area=b0,later_area=b1))
                            if trend:
                                ones[-side]=(i,e)
                                points.append(dict(type='B1' if side<0 else 'S1',state='confirmed',event=e['event'],known=e['known'],center=len(centers)-1,
                                    basis='trend_proxy_plus_locked_counter_edge'))
        if e['l']<=c['zg'] and e['h']>=c['zd'] and pending is None:
            c['last_index']=i;c['dd']=min(e['l'],c['dd']); c['gg']=max(e['h'],c['gg'])
            c['updates'].append(dict(event=e['event'],known=e['known'],dd=c['dd'],gg=c['gg'],count=i-c['first_index']+1))
        i+=1
    if pending:
        k,side=pending; e=edges[k]
        points.append(dict(type='B3' if side>0 else 'S3',state='candidate',event=e['event'],known=e['known'],reason='waiting_locked_return'))
    return dict(centers=centers,relations=relations,divergences=divs,points=points,
        structure='insufficient' if not centers else 'one_center' if len(centers)==1 else 'multi_center_proxy',
        upgrade9=[dict(event=u['event'],known=u['known'],center=i) for i,c in enumerate(centers) for u in c['updates'] if u['count']==9])

def snapshot(report):
    """Immutable events only; candidate tails, mutable center extensions excluded."""
    keys=('fractals','pens','segments','oscillator_divergences')
    result={k:report[k] for k in keys}
    result['lenses']={}
    for k,v in report['lenses'].items():
        result['lenses'][k]={key:v[key] for key in ('relations','divergences','upgrade9')}
        result['lenses'][k]['points']=[q for q in v['points'] if q['state']=='confirmed']
        result['lenses'][k]['centers']=[{a:q[a] for a in ('zd','zg','start','event','known','first_index')} for q in v['centers']]
    return result

def verify_prefix(bars,mode,root):
    from collections import Counter
    def flatten(obj,path=()):
        if isinstance(obj,dict):
            for key,v in obj.items():yield from flatten(v,path+(key,))
        else:
            for v in obj:yield path,v
    full=list(flatten(snapshot(root)))
    n=len(bars); cases=sorted(set([n]+[v['known']+1 for _,v in full]))
    for k in cases:
        got=Counter((p,json.dumps(v,sort_keys=True)) for p,v in flatten(snapshot(study(bars[:k],mode))))
        expected=Counter((p,json.dumps(v,sort_keys=True)) for p,v in full if v['known']<k)
        if got!=expected:raise ValueError(f'prefix invariant failed at {k}; {list((got-expected).keys())[:2]}')
    return len(cases)

def add_times(obj,bars):
    if isinstance(obj,list):
        for v in obj:add_times(v,bars)
    elif isinstance(obj,dict):
        for k,v in list(obj.items()):
            if k in ('event','comparison_event','start','known','feature_known') and isinstance(v,int) and 0<=v<len(bars):
                obj[k+'_time']=((bars[v].end if k in ('known','feature_known') else bars[v].time)).isoformat()
            elif isinstance(v,(dict,list)):add_times(v,bars)

def main(argv=None):
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('input');ap.add_argument('--source-tz');ap.add_argument('--clock-tz',default='America/New_York')
    ap.add_argument('--timestamp-role',choices=('open','close'),default='open');ap.add_argument('--levels',default='1')
    ap.add_argument('--anchor',default='09:30');ap.add_argument('--pen',choices=('old','new'),default='new')
    ap.add_argument('--as-of');ap.add_argument('--output');ap.add_argument('--check-prefixes',action='store_true');ap.add_argument('--gap-policy',choices=('bridge','split'),default='split')
    a=ap.parse_args(argv)
    try:
        levels=sorted(set(int(x) for x in a.levels.split(',')))
        if not levels or min(levels)<1 or max(levels)>120:raise ValueError('levels must be integer minutes from 1 through 120')
        hh,mm=map(int,a.anchor.split(':'))
        if not(0<=hh<24 and 0<=mm<60):raise ValueError('invalid anchor')
        tz=ZoneInfo(a.source_tz) if a.source_tz else None
        clock=ZoneInfo(a.clock_tz);raw=read(a.input,tz,a.timestamp_role)
        bars=[b for b in raw if not a.as_of or b.end<=dt(a.as_of,tz)]
        if not bars:raise ValueError('no closed bars as of cutoff')
        result=dict(schema='chan-analysis/1.0',profile='bounded-causal-v1',bars=len(bars),
            validated_input_rows=len(raw),gap_policy=a.gap_policy,clock=a.clock_tz,anchor=a.anchor,pen=a.pen,
            first_open=bars[0].time.isoformat(),as_of=bars[-1].end.isoformat(), levels={},
            gaps=[dict(after=p.end.isoformat(),before=q.time.isoformat(),missing_minutes=int((q.time-p.end)/MIN))
                for p,q in zip(bars,bars[1:]) if q.time>p.end])
        for level in levels:
            agg,drop=aggregate(bars,level,clock,hh*60+mm)
            runs=[]
            for b in agg:
                if not runs or (a.gap_policy=='split' and b.time!=runs[-1][-1].end):runs.append([])
                runs[-1].append(b)
            output=[]
            for run in runs:
                x=study(run,a.pen)
                if a.check_prefixes:x['prefix_checkpoints']=verify_prefix(run,a.pen,x)
                add_times(x,run)
                x['first_open']=run[0].time.isoformat();x['last_close']=run[-1].end.isoformat();x['bars']=len(run)
                output.append(x)
            result['levels'][str(level)]={'bars':len(agg),'dropped_incomplete_buckets':drop,'runs':output}
        data=json.dumps(result,ensure_ascii=False,indent=2,allow_nan=False)+'\n'
        if a.output:Path(a.output).write_text(data,encoding='utf-8')
        else:print(data,end='')
    except (ValueError,OSError,ZoneInfoNotFoundError) as e:ap.exit(2,f'error: {e}\n')
if __name__=='__main__':main()
