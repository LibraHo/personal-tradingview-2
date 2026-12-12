"""Timestamp and coverage checks shared by scanner cache reads and history paging."""
import asyncio
import time
import sys
from datetime import date, datetime, timedelta

from nasmarket_scan_native import (scan_bars_check, scan_bars_merge, scan_calendar_backfill, scan_calendar_page,
                                   scan_older_request, scan_older_chunk, scan_older_finish, scan_page_oldest, scan_merge_page, scan_due_close as due_close,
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
        scan_bars_check(self, time.time)

    async def merge(self, bars):
        self.check()
        if bars:
            await self.extend_calendar(scan_page_oldest(bars))
            scan_bars_merge(self, sys.modules[__name__], bars)

    async def extend_calendar(self, oldest):
        module = sys.modules[__name__]
        bounds = scan_calendar_backfill(self, module, oldest)
        if bounds is None:
            return
        reader, first, end = bounds
        while page := scan_calendar_page(self, module, reader, first, end):
            start, pending = page
            self.days.update(await pending)
            self.calendar_start = start.isoformat()
            end = start

    async def older(self, needed):
        request = scan_older_request(self, needed)
        if request is None:
            return False
        before, pending = request
        page = await pending
        chunk = scan_older_chunk(self, page, before)
        await self.merge(chunk)
        return scan_older_finish(self, page, chunk, before)
