"""Timestamp and coverage checks shared by scanner cache reads and history paging."""
import asyncio
import time
from datetime import date, datetime, timedelta

from nasmarket_scan_native import (scan_page_oldest, scan_merge_page, scan_due_close as due_close,
                                   scan_next_change as next_change, scan_history_limits)

from .monitor_sessions import ZONES, market_of
from .scan_calendar import annotate
from .scan_session_data import extended_bars, us_segments


class ScanBars(list):
    """Annotated rows plus their native candles, so another page can rebuild split aggregates."""
    def __init__(self, main, symbol, period, mode, source_period, aggregate, days, session_end):
        super().__init__()
        self.main,self.symbol,self.period,self.mode=main,symbol,period,mode
        self.source_period,self.aggregate=source_period,aggregate
        self.days=dict(days)
        self.session_end=session_end
        self.native={}
        self.cursor=None
        self.has_more=True
        self.scope=main.scope_for(symbol,source_period) if hasattr(main,'scope_for') else None
        self.calendar_start=min(days) if days else None
        self.empty_pages=0

    def check(self):
        if self.session_end is not None and time.time()>=self.session_end:
            raise ValueError('已到监控时段结束时间')
        if self.scope is not None and self.main.scope_for(self.symbol,self.source_period)!=self.scope:
            raise ValueError('行情复权口径已变更，请重试扫描')

    async def merge(self, bars):
        self.check()
        if not bars:
            return
        await self.extend_calendar(scan_page_oldest(bars))
        raw = scan_merge_page(self.native, bars)
        now=time.time()
        if self.mode=='regular' and not self.aggregate:
            self[:]=annotate(raw,self.symbol,self.period,self.days,now)
        else:
            self[:]=extended_bars(raw,self.period,us_segments(self.days,self.mode),now,self.aggregate)
        if self.cursor is None:
            self.cursor=raw[0]['time']

    async def extend_calendar(self, oldest):
        zone=ZONES[market_of(self.symbol)]
        oldest_day=datetime.fromtimestamp(oldest,zone).date()
        if not self.calendar_start or oldest_day.isoformat()>=self.calendar_start:
            return
        first=oldest_day.replace(day=1)-timedelta(days=7)
        feed=getattr(self.main,'market_data',None)
        if not hasattr(feed,'for_market'):
            return
        reader=getattr(feed.for_market(self.symbol,'trading_days').provider,'trading_days_between',None)
        if reader is None:
            if datetime.fromtimestamp(oldest,zone).date().isoformat()<self.calendar_start:
                raise ValueError('缺少历史交易日历，无法确认 K 线')
            return
        end=date.fromisoformat(self.calendar_start)
        while first<end:
            self.check()
            start=max(first,end-timedelta(days=360))
            self.days.update(await asyncio.to_thread(reader,self.symbol,start,end))
            self.calendar_start=start.isoformat()
            end=start

    async def older(self, needed):
        self.check()
        if not self.has_more or self.cursor is None:
            return False
        before=self.cursor
        limit=min(2000,max(2,needed-len(self)))
        if self.aggregate:
            limit=min(2000,limit*int(self.period[:-1])//60)
        if hasattr(self.main,'older_history_page'):
            page=await self.main.older_history_page(self.symbol,self.source_period,self.mode,before,limit,
                                                    scan=True,expansion=min(32,2**min(5,self.empty_pages)))
        else:
            page=await self.main.older_bars(self.symbol,self.source_period,self.mode,before,limit)
        self.check()
        if page.get('stale') or (self.scope and page.get('series_revision',self.scope)!=self.scope):
            raise ValueError('历史回补行情过期或复权口径已变更')
        chunk=[bar for bar in page['bars'] if bar['time']<before]
        await self.merge(chunk)
        self.cursor=page['next_before']
        self.has_more=page['has_more'] and self.cursor<before
        self.empty_pages=0 if chunk else self.empty_pages+1
        return bool(chunk) or self.has_more
