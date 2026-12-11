"""Source-separated breadth and limit-pool statistics. Missing values stay missing."""
import asyncio
import json
import time
import threading
import urllib.parse
import urllib.request
from datetime import datetime
from zoneinfo import ZoneInfo
from .radar import select_feed


try:
    from nasmarket_scan_native import limit_pool as _native_pool
except ImportError:
    _native_pool = None


def _fetch_pool_page(endpoint, day, page):
    params=dict(ut='7eea3edcaed734bea9cbfc24409ed989',dpt='wz.ztzt',Pageindex=page,pagesize=100,
                sort='fund:asc' if endpoint=='getTopicDTPool' else 'zdp:desc' if endpoint=='getTopicQSPool' else 'fbt:asc',date=day.replace('-',''))
    url='https://push2ex.eastmoney.com/'+endpoint+'?'+urllib.parse.urlencode(params)
    req=urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0','Referer':'https://quote.eastmoney.com/'})
    with urllib.request.urlopen(req,timeout=15) as response: return json.load(response)


def pool(endpoint, day):
    if _native_pool is not None:
        return _native_pool(endpoint, day, _fetch_pool_page, time.sleep, time.time)
    rows={}; total=None; page=0
    while True:
        raw=_fetch_pool_page(endpoint,day,page)
        data=raw.get('data')
        # qdate is the server's latest available date, not the requested historical
        # pool date (verified against OpenD historical closes on 2026-11-16).
        if raw.get('rc')!=0 or not isinstance(data,dict) or str(data.get('qdate',''))<day.replace('-',''):
            raise ValueError(endpoint+' 数据缺失或交易日期不符')
        total=int(data['tc']);before=len(rows)
        records=data.get('pool')
        if records is None and total==0:
            records=[]
        if not isinstance(records,list) or len(records)<min(100,max(0,total-page*100)):
            raise ValueError(endpoint+' 名单不完整')
        for r in records:
            code=str(r.get('c',''))
            if r.get('m') not in (0,1):continue
            symbol=('SH.' if r['m']==1 else 'SZ.')+code
            amount, float_cap, funds = r.get('amount'), r.get('ltsz'), r.get('fund')
            rows[symbol]={'symbol':symbol,'name':r.get('n',''),'change':r.get('zdp'),'streak':r.get('lbc'),
                          'reopen_count':r.get('zbc'),'industry':r.get('hybk'),
                          'turnover_amount':amount,'turnover_pct':r.get('hs'),'float_market_cap':float_cap,
                          'seal_to_turnover_pct':100*funds/amount if funds is not None and amount and amount>0 else None,
                          'seal_to_float_pct':100*funds/float_cap if funds is not None and float_cap and float_cap>0 else None,
                          'first_seal':r.get('fbt'),'last_seal':r.get('lbt'),'sealed_funds':r.get('fund'),'price':None if r.get('p') is None else r['p']/1000}
        if len(records)<100 or (page+1)*100>=total:break
        if len(rows)==before:raise ValueError('涨停池分页重复')
        page+=1
        if page>100:raise ValueError('涨停池分页超过上限')
        time.sleep(.3)
    return {'rows':list(rows.values()),'source_total':total,'trade_date':day,'upstream_latest_date':data.get('qdate'),'updated':time.time(),
            'coverage':len(rows)/total if total else 1,'source':'Eastmoney '+endpoint}


try:
    from nasmarket_scan_native import limit_ladder as _native_ladder
except ImportError:
    _native_ladder = None

try:
    from nasmarket_scan_native import breadth_sample as _native_sample, breadth_totals as _native_totals
except ImportError:
    _native_sample = _native_totals = None

LADDER_DEFINITION = '炸板为触及涨停但当前未封板的去重标的；炸板率=炸板/(炸板+当前封板)。晋级分母为上一交易日同高度涨停池，分子为今日连续高度增加者。按上游实际涨停池分类，不使用统一10%阈值。'

def ladder(current, previous, broken):
    if _native_ladder is not None and all(type(rows) is list for rows in (current, previous, broken)):
        summary = _native_ladder(current, previous, broken, LADDER_DEFINITION)
        if summary is not None:
            return summary
    now = {row['symbol']: row for row in current}
    missing_current = sum(type(row.get('streak')) is not int for row in current)
    missing_previous = sum(type(row.get('streak')) is not int for row in previous)
    levels=[];advances=[]
    for level in sorted({r['streak'] for r in current if isinstance(r.get('streak'),int)},reverse=True):
        rows=[r for r in current if r.get('streak')==level]
        levels.append({'level':level,'count':len(rows),'stocks':rows})
    warnings = []
    if missing_current:
        warnings.append(f'今日涨停池有 {missing_current} 只缺少连板天数，梯队仅列出有数据的股票，最高连板暂不可用。')
    if missing_previous or missing_current:
        warnings.append(f'晋级统计需要前后两个交易日的连板天数，昨日缺少 {missing_previous} 只，今日缺少 {missing_current} 只。')
    else:
        for level in sorted({r['streak'] for r in previous}):
            cohort=[r for r in previous if r['streak']==level]
            success=sum(1 for r in cohort if now.get(r['symbol'],{}).get('streak',0)>=level+1)
            advances.append({'from':level,'to':level+1,'denominator':len(cohort),'success':success,'rate':success/len(cohort)})
    failed={r['symbol'] for r in broken}-set(now)
    denominator=len(failed|set(now))
    return {'levels':levels,'max_streak':None if missing_current else max((r['streak'] for r in current),default=0),'promotion':advances,'warnings':warnings,
        'broken_count':len(failed),'broken_denominator':denominator,'broken_rate':len(failed)/denominator if denominator else None,
        'definition':LADDER_DEFINITION}


POOL_ENDPOINTS = {'up':'getTopicZTPool', 'broken':'getTopicZBPool', 'down':'getTopicDTPool',
                  'strong':'getTopicQSPool', 'previous':'getTopicZTPool'}


class EastmoneyLimits:
    source_id = 'eastmoney'
    live_adjustments = ()
    adjustments = ()

    @staticmethod
    def limit_pool(kind, day):
        return pool(POOL_ENDPOINTS[kind], day)


class Analytics:
    def __init__(self, service):
        self.service = service
        self.state, self.tasks = {}, {}
        self.board_lock = threading.Lock()
        feed = getattr(getattr(service, 'main', None), 'market_data', None)
        selected = select_feed(feed, 'CN', 'limit_pool')
        if selected is not feed or (selected and callable(getattr(selected.provider, 'limit_pool', None))):
            self.pool_source = selected.provider.source_id
            # An explicit route must surface missing capabilities and permission errors.
            self.pool_feed = selected
        else:
            self.pool_feed = None
            self.pool_source = EastmoneyLimits.source_id
        self.snapshot_feed = select_feed(feed, 'CN', 'snapshots')

    def read_pool(self, kind, day):
        method = self.pool_feed.feature('limit_pool') if self.pool_feed else EastmoneyLimits.limit_pool
        result = method(kind, day)
        if result.get('stale'):
            raise ValueError(result.get('error') or '涨跌停池未更新')
        if result.get('trade_date', day) != day:
            raise ValueError('涨跌停池返回了其他交易日')
        if not isinstance(result.get('rows'), list):
            raise ValueError(self.pool_source+' 涨跌停池缺少股票名单')
        return {**result, 'source':result.get('source') or self.pool_source}

    def limit_board(self, day=None):
        now=datetime.now(ZoneInfo('Asia/Shanghai'))
        today=now.date().isoformat()
        days=self.service.calendar.days('SH.600000')
        dates=sorted((d for d in days if d<today or (d==today and (now.hour,now.minute)>=(9,25))), reverse=True)[:5]
        if not dates:
            raise ValueError('暂无沪深交易日历')
        day=day or dates[0]
        if day not in dates:
            raise ValueError('请选择最近五个交易日')
        def fetch():
            sealed=self.read_pool('up',day)['rows']
            opened=self.read_pool('broken',day)['rows']
            current={r['symbol'] for r in sealed}
            broken=[r for r in opened if r['symbol'] not in current]
            return {'trade_date':day,'sealed':sealed,'broken':broken}
        snapshot=self.service.radar.cached('limit-board:v3:'+self.pool_source+':'+day,120,fetch,lock=self.board_lock)
        return {**snapshot,'dates':dates,'source':self.pool_source+'沪深涨停池、炸板池'}

    def get(self, market, refresh=False):
        if market not in ('CN','US'):raise ValueError('市场无效')
        state=self.state.get(market)
        if market not in self.tasks and (not state or refresh or time.time()-state.get('updated',0)>300):
            self.state[market]={'status':'running','done':0,'total':0,'updated':time.time(),'previous':state.get('result') if state else None}
            self.tasks[market]=self.service.launch(self.run(market))
        return self.state[market]

    async def run(self,market):
        state=self.state[market]
        try:
            result=await (self.cn(state) if market=='CN' else self.us(state))
            state.update(status='completed',result=result,updated=time.time())
        except Exception as e:state.update(status='failed',error=str(e),updated=time.time())
        finally:self.tasks.pop(market,None)

    async def cn(self,state):
        s=self.service;days=await asyncio.to_thread(s.calendar.days,'SH.600000')
        now=datetime.now(ZoneInfo('Asia/Shanghai'));today=str(now.date())
        eligible=sorted(d for d in days if d<today or (d==today and now.hour>=9))
        if len(eligible) < 2:
            raise ValueError('交易日历需要覆盖最近两个沪深交易日')
        current,previous=eligible[-1],eligible[-2]
        pools={};state['total']=5
        for name, day in [('up',current), ('broken',current), ('down',current), ('previous',previous), ('strong',previous)]:
            try:pools[name]=await asyncio.to_thread(s.radar.cached,'pool:'+self.pool_source+':'+name+':'+day,120,lambda key=name,d=day:self.read_pool(key,d))
            except Exception as e:pools[name]={'error':str(e),'rows':None}
            state['done']+=1
        result={'market':'CN','trade_date':current,'previous_trade_date':previous,'pools':pools,'source':self.pool_source+'涨跌停池 + '+self.snapshot_feed.provider.source_id+' 快照',
                'scope':'沪深证券，按上游涨停、炸板、跌停和强势池统计',
                'coverage_note':'覆盖率为返回去重沪深标的/数据源公布池总数；不能代表全市场覆盖率。停牌或未返回快照从反馈分母中排除。'}
        if all(pools[k].get('rows') is not None and not pools[k].get('stale') for k in ('up','broken')):
            result.update(ladder(pools['up']['rows'],pools['previous'].get('rows') or [],pools['broken']['rows']))
            if pools['previous'].get('rows') is None or pools['previous'].get('stale'):
                result['promotion']=[];result['promotion_error']='昨日涨停池缺失或过期，不能计算晋级'
        result['feedback']={}
        for key in ('previous','strong'):
            cohort=pools[key].get('rows')
            if cohort is None:result['feedback'][key]={'error':pools[key]['error']};continue
            values=[];missing=[];details=[]
            for start in range(0,len(cohort),100):
                codes=[r['symbol'] for r in cohort[start:start+100]]
                try:
                    quotes, stale = await asyncio.to_thread(self.snapshot_feed.snapshots, codes)
                except (ValueError, RuntimeError, OSError) as exc:
                    result['feedback'][key] = {'error':str(exc), 'source':self.snapshot_feed.provider.source_id}
                    break
                by={r['symbol']:r for r in quotes}
                for code in codes:
                    q=by.get(code,{})
                    if stale or q.get('change_percent') is None or not str(q.get('update_time','')).startswith(current):missing.append(code)
                    else:values.append(q['change_percent']);details.append(q)
            if 'error' in result['feedback'].get(key, {}):
                continue
            result['feedback'][key]={'cohort_date':previous,'trade_date':current,'expected':len(cohort),'denominator':len(values),
                'coverage':len(values)/len(cohort) if cohort else None,'average_change':sum(values)/len(values) if values else None,
                'up_ratio':sum(v>0 for v in values)/len(values) if values else None,'missing':missing,'quotes':details,
                'definition':'昨日数据源涨停池/强势池固定成分，今日快照涨跌幅等权平均；只纳入行情日期为今日的有效标的'}
        return result

    async def us(self,state):
        s=self.service;watch=s.watchlists()
        symbols=sorted({c for g in watch['groups'] for c in g.get('symbols',[]) if c.startswith('US.') and '.LIST' not in c and '.BK' not in c})
        state['total']=len(symbols)+13
        rows=[];failed=[]
        for symbol in symbols:
            try:
                history=await s.load(symbol,'1d')
                if _native_sample is not None:
                    rows.append(_native_sample(symbol,history,None))
                else:
                    bars=[b for b in history if b['confirmed']]
                    if len(bars)<51:raise ValueError('MA50 与涨跌需要至少51根完整日线')
                    close=bars[-1]['close'];prev=bars[-2]['close']
                    rows.append({'symbol':symbol,'time':bars[-1]['time'],'change':(close/prev-1)*100,
                        'ma20':close>sum(b['close'] for b in bars[-20:])/20,'ma50':close>sum(b['close'] for b in bars[-50:])/50,
                        'new_high':close>max(b['close'] for b in bars[-253:-1]) if len(bars)>=253 else None,
                        'new_low':close<min(b['close'] for b in bars[-253:-1]) if len(bars)>=253 else None})
            except Exception as e:failed.append({'symbol':symbol,'error':str(getattr(e,'detail',e))})
            state['done']+=1
        from .radar import US_SECTORS
        proxies=[]
        for code,name in [*US_SECTORS,('SPY','市值加权'),('RSP','等权')]:
            try:
                history=await s.load('US.'+code,'1d')
                if _native_sample is not None:
                    proxies.append(_native_sample('US.'+code,history,name))
                else:
                    bars=[b for b in history if b['confirmed']]
                    proxies.append({'symbol':'US.'+code,'name':name,'change':(bars[-1]['close']/bars[-2]['close']-1)*100,'time':bars[-1]['time'],'instrument':'ETF proxy'})
            except Exception as e:proxies.append({'symbol':'US.'+code,'name':name,'error':str(getattr(e,'detail',e))})
            state['done']+=1
        if _native_totals is not None:
            totals=_native_totals(rows,proxies,len(symbols))
        else:
            n=len(rows);long=[r for r in rows if r['new_high'] is not None]
            totals={
                'expected':len(symbols), 'denominator':n, 'coverage':n/len(symbols) if symbols else None,
                'above_ma20_ratio':sum(r['ma20'] for r in rows)/n if n else None,
                'above_ma50_ratio':sum(r['ma50'] for r in rows)/n if n else None,
                'high_low_denominator':len(long), 'new_high':sum(r['new_high'] for r in long),
                'new_low':sum(r['new_low'] for r in long), 'up':sum(r['change']>0 for r in rows),
                'down':sum(r['change']<0 for r in rows), 'flat':sum(r['change']==0 for r in rows),
                'up_ratio':sum(r['change']>0 for r in rows)/n if n else None,
                'industry_diffusion':{
                    'up':sum(r.get('change',0)>0 for r in proxies[:11]),
                    'denominator':sum('change' in r for r in proxies[:11]),
                    'definition':'11行业ETF中当日上涨的ETF比例，不代表个股宽度'}}
        history = select_feed(getattr(s.main, 'market_data', None), 'US', 'history')
        return {'market':'US', 'source':history.provider.source_id if history else None, 'scope':'NAS 美股关注列表去重样本（可能含 ETF），不是全市场或标普500成分股',
            **totals,'rows':rows,'failures':failed,'proxies':proxies,
            'trade_date':datetime.fromtimestamp(rows[0]['time'],ZoneInfo('America/New_York')).date().isoformat() if rows else None,
            'definition':'最近完成交易日；MA20/MA50含当日收盘；新高/新低为当日收盘严格超过/低于前252根日线收盘极值；不足253根从该指标分母排除。均采用与图表一致的价格口径。'}
