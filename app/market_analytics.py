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


from nasmarket_scan_native import (
    CohortFeedback, board_pools, breadth_sample, breadth_totals, cohort_ladder,
    limit_dates, limit_pool,
)


def _fetch_pool_page(endpoint, day, page):
    params=dict(ut='7eea3edcaed734bea9cbfc24409ed989',dpt='wz.ztzt',Pageindex=page,pagesize=100,
                sort='fund:asc' if endpoint=='getTopicDTPool' else 'zdp:desc' if endpoint=='getTopicQSPool' else 'fbt:asc',date=day.replace('-',''))
    url='https://push2ex.eastmoney.com/'+endpoint+'?'+urllib.parse.urlencode(params)
    req=urllib.request.Request(url,headers={'User-Agent':'Mozilla/5.0','Referer':'https://quote.eastmoney.com/'})
    with urllib.request.urlopen(req,timeout=15) as response: return json.load(response)


def pool(endpoint, day):
    return limit_pool(endpoint, day, _fetch_pool_page, time.sleep, time.time)


LADDER_DEFINITION = '炸板为触及涨停但当前未封板的去重标的；炸板率=炸板/(炸板+当前封板)。晋级分母为上一交易日同高度涨停池，分子为今日连续高度增加者。按上游实际涨停池分类，不使用统一10%阈值。'

def ladder(current, previous, broken):
    return cohort_ladder(list(current), list(previous), list(broken), LADDER_DEFINITION)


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
        dates=limit_dates(days,today,now.hour,now.minute,True)
        day=day or dates[0]
        if day not in dates:
            raise ValueError('请选择最近五个交易日')
        def fetch():
            sealed=self.read_pool('up',day)['rows']
            opened=self.read_pool('broken',day)['rows']
            return board_pools(day,sealed,opened)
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
        current,previous=limit_dates(days,today,now.hour,now.minute,False)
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
            feedback=CohortFeedback(previous,current,cohort)
            for start in range(0,len(cohort),100):
                codes=feedback.codes(start)
                try:
                    quotes, stale = await asyncio.to_thread(self.snapshot_feed.snapshots, codes)
                except (ValueError, RuntimeError, OSError) as exc:
                    result['feedback'][key] = {'error':str(exc), 'source':self.snapshot_feed.provider.source_id}
                    break
                feedback.record(codes,quotes,stale)
            else:
                result['feedback'][key]=feedback.result()
        return result

    async def us(self,state):
        s=self.service;watch=s.watchlists()
        symbols=sorted({c for g in watch['groups'] for c in g.get('symbols',[]) if c.startswith('US.') and '.LIST' not in c and '.BK' not in c})
        state['total']=len(symbols)+13
        rows=[];failed=[]
        for symbol in symbols:
            try:
                history=await s.load(symbol,'1d')
                rows.append(breadth_sample(symbol,history,None))
            except Exception as e:failed.append({'symbol':symbol,'error':str(getattr(e,'detail',e))})
            state['done']+=1
        from .radar import US_SECTORS
        proxies=[]
        for code,name in [*US_SECTORS,('SPY','市值加权'),('RSP','等权')]:
            try:
                history=await s.load('US.'+code,'1d')
                proxies.append(breadth_sample('US.'+code,history,name))
            except Exception as e:proxies.append({'symbol':'US.'+code,'name':name,'error':str(getattr(e,'detail',e))})
            state['done']+=1
        totals=breadth_totals(rows,proxies,len(symbols))
        history = select_feed(getattr(s.main, 'market_data', None), 'US', 'history')
        return {'market':'US', 'source':history.provider.source_id if history else None, 'scope':'NAS 美股关注列表去重样本（可能含 ETF），不是全市场或标普500成分股',
            **totals,'rows':rows,'failures':failed,'proxies':proxies,
            'trade_date':datetime.fromtimestamp(rows[0]['time'],ZoneInfo('America/New_York')).date().isoformat() if rows else None,
            'definition':'最近完成交易日；MA20/MA50含当日收盘；新高/新低为当日收盘严格超过/低于前252根日线收盘极值；不足253根从该指标分母排除。均采用与图表一致的价格口径。'}
