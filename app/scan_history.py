"""Timestamp and coverage checks shared by scanner cache reads and history paging."""
import asyncio
import math
import time
from datetime import date, datetime, timedelta

from .monitor_sessions import ZONES, market_of, market_segments
from .scan_calendar import annotate
from .scan_session_data import extended_bars, us_segments


def due_close(days,symbol,period,mode,now):
    market=market_of(symbol)
    zone=ZONES[market]
    intraday=period.endswith('m') and (market=='US' or period!='240m')
    width=int(period[:-1])*60 if intraday else 0
    seen=set()
    for label in sorted(days,reverse=True):
        day=date.fromisoformat(label)
        midnight=datetime.combine(day,datetime.min.time(),zone)
        segments=market_segments(market,days[label])
        if not segments:
            continue
        if not intraday:
            bucket=(day.isocalendar()[:2] if period=='1w' else (day.year,day.month) if period=='1mo' else day)
            if bucket in seen:
                continue
            seen.add(bucket)
        for a,b,kind in reversed(segments):
            if kind!='regular' and (mode=='regular' or (kind=='all' and mode!='all')):
                continue
            start=(midnight+timedelta(minutes=a)).timestamp()
            end=(midnight+timedelta(minutes=b)).timestamp()
            if end<=now:
                return end
            if intraday and start+width<=now:
                return start+int((now-start)//width)*width
            if not intraday:
                break
    return None


def next_change(days,symbol,period,mode,now,live):
    """Earliest next decision boundary; invalidate previews during the open session."""
    market=market_of(symbol)
    zone=ZONES[market]
    start_day=(datetime.fromtimestamp(now,zone).date()-timedelta(days=1)).isoformat()
    width=int(period[:-1])*60 if period.endswith('m') else 0
    for day in sorted(d for d in days if d>=start_day):
        midnight=datetime.fromisoformat(day).replace(tzinfo=zone)
        for a,b,kind in market_segments(market,days[day]):
            if kind!='regular' and (mode=='regular' or (kind=='all' and mode!='all')):
                continue
            start=(midnight+timedelta(minutes=a)).timestamp()
            end=(midnight+timedelta(minutes=b)).timestamp()
            if end<=now:
                continue
            if live and now<start:
                return start
            if live:
                return min(end,int(now//60)*60+60)
            if width:
                return min(end,start+(max(0,int((now-start)//width))+1)*width)
            return end
    return int(now//60)*60+60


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
        if any(not all(isinstance(b.get(k),(int,float)) and math.isfinite(b[k]) for k in ('time','open','high','low','close')) for b in bars):
            raise ValueError('行情包含无效数值')
        await self.extend_calendar(min(b['time'] for b in bars))
        self.native.update((b['time'],b) for b in bars)
        raw=[self.native[t] for t in sorted(self.native)]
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
