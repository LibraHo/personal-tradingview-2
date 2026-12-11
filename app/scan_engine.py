"""Read-only scanner uses the same indicator calculations as the chart."""
import bisect
import math
import os
import time
from .indicators import calculate, check_inputs
from .stock_watch_signals import STRUCTURE_LINES, structure_lines, DIVERGENCE_LINES, divergence_lines
from .tdx_indicators import SPEC as TDX_SPEC

_native_compare = _native_timeline = _native_scan_rules = None
if os.getenv('NAS_MARKET_RUST_COMPARE') == '1':
    try:
        from nasmarket_scan_native import compare_series as _native_compare
        from nasmarket_scan_native import RuleTimeline as _native_timeline
        from nasmarket_scan_native import ScanRules as _native_scan_rules
    except ImportError:
        pass

PERIODS = {'1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'}
LINES = {'PRICE':['close','open','high','low','volume'], 'NUMBER':[],
 'SMA':['main'],'EMA':['main'],'SIXPULSE':['REDS','GREENS','MACD','KDJ','RSI','LWR','BBI','MTM'],
 'MFI':['main'], 'KC':['upper','mid','lower'], 'TRIX':['main','signal'], 'PPO':['main','signal','hist'], 'AROON':['up','down'], 'AO':['hist'],
 'KDJ':['k','d','j'], 'MACD':['macd','signal','hist', *STRUCTURE_LINES, *DIVERGENCE_LINES],'RSI':['main'],'BOLL':['upper','mid','lower'],
 'VOLUME':['volume','average'],'DMI':['plus_di','minus_di','adx'],'ATR':['main'], 'VORTEX':['VI+','VI-']}
OPS = {'gt','gte','lt','lte','eq','cross_above','cross_below','reach','fall','enter_eq','rise_eq','fall_eq'}
LINES.update({name: [key for key, value in item['outputs'].items() if value is not None]
              for name, item in TDX_SPEC['indicators'].items()})


def validate_plan(p):
    if not isinstance(p, dict): raise ValueError('方案须为对象')
    if p.get('scope',{}).get('market') not in (None,'US','CN'):raise ValueError('市场须为 US 或 CN')
    if not 1 <= len(p.get('rules', [])) <= 12: raise ValueError('需要 1–12 个条件')
    if not p.get('periods') or any(x not in PERIODS for x in p['periods']): raise ValueError('周期无效')
    if p.get('join','all') not in ('all','any'): raise ValueError('组合无效')
    if type(p.get('lookback',1)) is not int or not 1 <= p.get('lookback',1) <= 50: raise ValueError('回看须为 1–50')
    for r in p['rules']:
        if r.get('op') not in OPS: raise ValueError('比较方式无效')
        if r.get('period') and r['period'] not in PERIODS: raise ValueError('条件周期无效')
        for key, default, low, high in [('offset',0,0,250),('window',1,1,250),('min_count',1,1,250)]:
            if type(r.get(key,default)) is not int or not low<=r.get(key,default)<=high: raise ValueError('历史条件参数无效')
        if r.get('temporal','current') not in ('current','all','any','count','streak'): raise ValueError('历史条件类型无效')
        maximum=r.get('max_count')
        if maximum is not None and (type(maximum) is not int or not r.get('min_count',1)<=maximum<=250): raise ValueError('次数上限无效')
        if r.get('temporal')=='count' and r.get('min_count',1)>r.get('window',1): raise ValueError('次数不能超过窗口')
        for o in (r.get('left',{}),r.get('right',{})):
            if type(o.get('offset',0)) is not int or not 0<=o.get('offset',0)<=250: raise ValueError('指标历史偏移无效')
            if o.get('name') not in LINES: raise ValueError('指标无效')
            if o['name'] != 'NUMBER' and o.get('line') not in LINES[o['name']]: raise ValueError('输出线无效')
            item = TDX_SPEC['indicators'].get(o['name'], {})
            market, period = item.get('market'), item.get('period')
            if market and p.get('scope', {}).get('market') not in (None, market):
                raise ValueError(item['label'] + '仅适用于沪深A股')
            if period and any(value != period for value in ([r['period']] if r.get('period') else p['periods'])):
                label = {'60m':'1小时','120m':'2小时','1d':'日线'}.get(period, period)
                raise ValueError(item['label'] + '仅适用于' + label + '周期')
            for k,v in o.get('params',{}).items():
                if not isinstance(v,(int,float)) or isinstance(v,bool) or not math.isfinite(v) or not 0<v<=500 or (k!='stddev' and int(v)!=v): raise ValueError('指标参数无效')
            if o['name']=='NUMBER' and (not isinstance(o.get('value'),(int,float)) or not math.isfinite(o['value'])): raise ValueError('数值无效')
            if not isinstance(o.get('scale',1),(int,float)) or not math.isfinite(o.get('scale',1)) or abs(o.get('scale',1))>100000: raise ValueError('倍数无效')
    return p


class HistoryShortage(ValueError):
    def __init__(self, period, needed, available):
        self.period, self.needed, self.available = period, needed, available
        super().__init__(f'{period} 指标历史不足：至少需要 {needed} 根，当前可用 {available} 根')


def graph_history():
    lengths = {}
    for key, op, args in TDX_SPEC['nodes']:
        count = max((lengths.get(a, 1) for a in args if isinstance(a, str)), default=1)
        if op in ('ma','sum','hhv','llv'):
            count += int(args[1])-1
        elif op in ('ref','filter'):
            count += int(args[1])
        elif op == 'cross':
            count += 1
        elif op == 'session_volume_ratio':
            count += int(args[1])*max(1,len(args)-2)
        lengths[key] = count
    return lengths


GRAPH_HISTORY = graph_history()
DEFAULT_PERIODS = {'SMA':20,'EMA':20,'RSI':14,'BOLL':20,'VOLUME':20,'DMI':14,'ATR':14}


def operand_history(o):
    from .sixpulse import DEFAULTS as six_defaults
    name, line, params = o['name'], o.get('line'), o.get('params',{})
    n = int(params.get('period',DEFAULT_PERIODS.get(name,1)))
    if name in TDX_SPEC['indicators']:
        count = GRAPH_HISTORY.get(TDX_SPEC['indicators'][name]['outputs'][line],1)
    elif name in ('MACD','PPO'):
        count = int(max(params.get('fast',12),params.get('slow',26)) + params.get('signal',9))
    elif name == 'TRIX':
        count = int(params.get('period',15))*3-1 + (int(params.get('signal',9))-1 if line=='signal' else 0)
    elif name == 'SIXPULSE':
        p={**six_defaults,**params}
        lines={'MACD':p['slow']+p['signal'],'KDJ':p['kdjPeriod'],'RSI':p['rsiSlow']+1,
               'LWR':p['lwrPeriod'],'BBI':max(p[f'bbi{i}'] for i in range(1,5)),
               'MTM':p['mtmSlow']+p['mtmSlowSmooth']}
        count=int(lines.get(line,max(lines.values())))
    elif name == 'KC':
        count=int(max(params.get('period',20),params.get('atrPeriod',10) if line!='mid' else 1))
    elif name in ('KDJ','MFI','AROON','VORTEX'):
        count=int(params.get('period',{'KDJ':9,'MFI':14,'AROON':25,'VORTEX':14}[name])) + int(name in ('VORTEX','AROON','MFI'))
    elif name == 'AO':
        count=int(params.get('slow',34))
    else:
        count=n*2 if name=='DMI' else n
    return count + o.get('offset',0)


def rule_history(rule):
    span = rule.get('window',1) if rule.get('temporal') in ('all','any','count') else 1
    prior = int(rule['op'] not in ('gt','gte','lt','lte','eq'))
    return max(operand_history(rule[side]) for side in ('left','right')) + prior + span-1


def series(bars, o):
    name, line = o['name'], o.get('line')
    defaults=DEFAULT_PERIODS
    params={**({'period':defaults[name]} if name in defaults else {}),**o.get('params',{})}
    if name == 'PRICE' and line == 'volume':
        check_inputs(bars, name, ['volume'])
    else:
        check_inputs(bars, name)
    if name == 'NUMBER': result = [o['value']]*len(bars)
    elif name == 'PRICE': result = [b[line] for b in bars]
    else:
        values = calculate(bars, name, params)
        if name == 'MACD' and line in STRUCTURE_LINES:
            result = structure_lines(bars, values['macd'], values['hist'])[line]
        elif name == 'MACD' and line in DIVERGENCE_LINES:
            result = divergence_lines(bars, values['macd'])[line]
        elif name == 'SIXPULSE' and line in ('REDS','GREENS'):
            result = [None if x is None else x if line=='REDS' else 6-x for x in values['SCORE']]
        else: result = values[line]
    scale = o.get('scale',1)
    warmup=int(params.get('period',1)) if name in defaults else 1
    if name=='MACD' and line not in (*STRUCTURE_LINES,*DIVERGENCE_LINES):warmup=int(params.get('slow',26))+int(params.get('signal',9))
    if name=='DMI':warmup*=2
    values=[v*scale if i>=warmup-1 and v is not None and math.isfinite(v) else None for i,v in enumerate(result)]
    offset=o.get('offset',0)
    return [values[i-offset] if i>=offset else None for i in range(len(values))]


def compare(a,b,op,j):
    if j<0: return None
    x,y=a[j],b[j]
    if x is None or y is None: return None
    if op in ('cross_above','cross_below','reach','fall','enter_eq','rise_eq','fall_eq'):
        if j==0 or a[j-1] is None or b[j-1] is None: return None
        px,py=a[j-1],b[j-1]
        return {'cross_above':lambda:px<=py and x>y,'cross_below':lambda:px>=py and x<y,'reach':lambda:px<py and x>=y,'fall':lambda:px>py and x<=y,'enter_eq':lambda:px!=py and x==y,'rise_eq':lambda:px<py and x==y,'fall_eq':lambda:px>py and x==y}[op]()
    return {'gt':lambda:x>y,'gte':lambda:x>=y,'lt':lambda:x<y,'lte':lambda:x<=y,'eq':lambda:x==y}[op]()


def compare_series(left, right, op):
    if _native_compare is not None:
        states = _native_compare(left, right, op)
        if states is not None:
            return states
    return [compare(left, right, op, index) for index in range(len(left))]


def temporal_check(states,j,r):
    mode=r.get('temporal','current')
    if j<0 or states[j] is None: return False,False,{}
    if mode=='current':return states[j],True,{}
    minimum,maximum=r.get('min_count',1),r.get('max_count')
    if mode=='streak':
        n=0;k=j
        while k>=0 and states[k] is True:n+=1;k-=1
        exact=k>=0 and states[k] is False
        evidence={'streak':n,'streak_exact':exact}
        # A known lower bound proves >=N; an upper bound needs a known start.
        if not exact and n<minimum:return False,False,evidence
        if maximum is not None and not exact and n<=maximum:return False,False,evidence
        return n>=minimum and (maximum is None or n<=maximum),True,evidence
    window=r.get('window',1)
    values=states[max(0,j-window+1):j+1]
    if len(values)!=window or any(v is None for v in values):return False,False,{'window':window}
    count=sum(values)
    ok=count==window if mode=='all' else count>0 if mode=='any' else count>=minimum and (maximum is None or count<=maximum)
    return ok,True,{'count':count,'window':window}



def build_timeline(rows, ends, starts, states, rule, cross_period):
    if _native_compare is None or _native_timeline is None:
        return None
    confirmed = []
    if cross_period:
        # Keep arbitrary-precision clocks and nonstandard numeric objects on the reference path.
        if any(type(t) is not int or abs(t) >= 2**53 for clock in (ends, starts) for t in clock):
            return None
        if any('confirmed' not in row for row in rows):
            return None
        confirmed = [bool(row['confirmed']) for row in rows]
    return _native_timeline(ends if cross_period else [], starts if cross_period else [], confirmed,
                            states, rule.get('temporal', 'current'), rule.get('offset', 0),
                            rule.get('window', 1), rule.get('min_count', 1), rule.get('max_count'))


def aligned_index(index, rows, ends, starts, cutoff, preview, cross_period):
    if not cross_period:
        return index
    j = bisect.bisect_right(ends, cutoff) - 1
    while j >= 0 and not rows[j]['confirmed']:
        j -= 1
    if preview:
        candidate = bisect.bisect_right(starts, cutoff) - 1
        if candidate >= 0 and not rows[candidate]['confirmed']:
            return candidate
    return j


def evaluate(data, plan, period, history_limit=None, *, strict=False, since=None):
    """Evaluate each decision using only candles available at that instant."""
    validate_plan(plan)
    live = plan.get('live',True)
    base = data[period]
    decisions = [i for i,b in enumerate(base) if live or b['confirmed']]
    lookback=plan.get('lookback',1)
    if strict and len(decisions)<lookback:
        raise HistoryShortage(period,lookback,len(decisions))
    if not decisions: raise ValueError('无已完成 K 线')
    strict_index=decisions[-min(len(decisions),lookback)]
    sources = []
    compiled = _native_scan_rules(plan.get('join','all')=='all',HistoryShortage) if _native_scan_rules else None
    cross_period_rules = False
    for rule in plan['rules']:
        rp = rule.get('period') or period
        rows = data[rp]
        a,b=series(rows,rule['left']),series(rows,rule['right'])
        ends = [row['close_time'] for row in rows]
        starts = [row.get('open_time', row['time']) for row in rows]
        states = compare_series(a, b, rule['op'])
        timeline = build_timeline(rows, ends, starts, states, rule, rp != period)
        needed = rule_history(rule)
        cross_period_rules |= rp != period
        if timeline is None or type(rule) is not dict:
            compiled = None
        elif compiled is not None:
            compiled.add(rule,needed,rp,rp != period,rows,a,b,timeline)
        sources.append((rule, needed, rp, rows, a, b, ends, states, starts, timeline))
    results=[]
    for idx in decisions[-(history_limit or plan.get('lookback',1)):]:
        decision = base[idx]['close_time']
        preview = live and not base[idx]['confirmed']
        cutoff = min(decision, time.time()) if preview else decision
        required = strict and (idx>=strict_index or (since is not None and base[idx]['time']>=since))
        ordinary_cutoff = type(cutoff) in (float, int) and abs(cutoff) < 2**53
        if compiled is not None and (not cross_period_rules or ordinary_cutoff):
            matched,valid,checks = compiled.check(idx,cutoff if cross_period_rules else 0,bool(preview),bool(required))
            results.append(dict(match=matched,valid=valid,time=base[idx]['time'],close_time=decision,checks=checks,confirmed=base[idx]['confirmed']))
            continue
        checks=[]
        for r,count,rp,rows,a,b,ends,states,starts,timeline in sources:
            cross_period = rp != period
            if timeline is not None and (not cross_period or ordinary_cutoff):
                j, ok, valid, evidence = timeline.check(idx, cross_period, cutoff if cross_period else 0, bool(preview))
            else:
                j = aligned_index(idx, rows, ends, starts, cutoff, preview, cross_period) - r.get('offset', 0)
                ok, valid, evidence = temporal_check(states, j, r)
            if required and j+1<count:
                raise HistoryShortage(rp,len(rows)+count-j-1,len(rows))
            x,y = (a[j],b[j]) if j>=0 else (None,None)
            px,py = (a[j-1],b[j-1]) if j>0 else (None,None)
            if required and not valid:
                if r.get('temporal')=='streak' and states[j] is True and not evidence.get('streak_exact'):
                    raise HistoryShortage(rp,len(rows)+1,len(rows))
                raise ValueError(f"{rp} 指标数据缺失：{r['left']['name']} / {r['right']['name']}，无法判断本次条件")
            checks.append({'ok':ok,'valid':valid,'left':x,'right':y,'previous_left':px,'previous_right':py,'period':rp,'time':rows[j]['time'] if j>=0 else None,'offset':r.get('offset',0),'temporal':r.get('temporal','current'),'name':r.get('name',''),'left_time':rows[j-r['left'].get('offset',0)]['time'] if j>=r['left'].get('offset',0) else None,'right_time':rows[j-r['right'].get('offset',0)]['time'] if j>=r['right'].get('offset',0) else None,**evidence})
        # Missing inputs never produce a valid scan, including OR plans.
        if not all(c['valid'] for c in checks):
            results.append({'match':False,'valid':False,'time':base[idx]['time'],'close_time':decision,'checks':checks,'confirmed':base[idx]['confirmed']})
            continue
        match = all(c['ok'] for c in checks) if plan.get('join','all')=='all' else any(c['ok'] for c in checks)
        results.append({'match':match,'valid':True,'time':base[idx]['time'],'close_time':decision,'checks':checks,'confirmed':base[idx]['confirmed']})
    if not results or not results[-1]['valid']:
        missing = []
        for index, check in enumerate(results[-1]['checks'] if results else []):
            if not check['valid']:
                rule = plan['rules'][index]
                operands = ' / '.join(value['name'] + '.' + value.get('line', '') for value in (rule['left'], rule['right']) if value['name'] != 'NUMBER')
                missing.append((rule.get('name') or '条件 '+str(index+1)) + '（' + operands + ' · ' + check['period'] + '）')
        raise ValueError('指标预热数据不足或数据缺失' + ('：'+'；'.join(missing) if missing else ''))
    return results
