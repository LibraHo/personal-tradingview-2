"""Source-separated breadth and limit-pool statistics. Missing values stay missing."""
import json
import sys
import time
import threading
import urllib.parse
import urllib.request
from datetime import datetime
from zoneinfo import ZoneInfo
from .radar import select_feed
from .scan_io import drive

from nasmarket_scan_native import (
    analytics_board, analytics_cn, analytics_us, analytics_report, board_snapshot,
    analytics_task, checked_limit_pool, cohort_ladder, limit_pool,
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
        return checked_limit_pool(method(kind, day), day, self.pool_source)

    def limit_board(self, day=None):
        return analytics_board(self, sys.modules[__name__], day)

    def get(self, market, refresh=False):
        return analytics_task(self, market, refresh, time.time)

    async def run(self, market):
        try:
            await drive(analytics_report(self, market, time.time))
        finally:
            self.tasks.pop(market, None)

    async def cn(self, state):
        return await drive(analytics_cn(self, state, sys.modules[__name__]))

    async def us(self, state):
        from .radar import US_SECTORS
        return await drive(analytics_us(self.service, state, US_SECTORS, sys.modules[__name__]))
