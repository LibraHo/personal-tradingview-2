"""Timestamp and coverage checks shared by scanner cache reads and history paging."""
import asyncio
import time
import sys
from datetime import date, datetime, timedelta

from nasmarket_scan_native import (
    scan_bars_check, scan_merge, scan_extend_calendar, scan_older,
    scan_due_close as due_close, scan_next_change as next_change, scan_history_limits,
)
from .scan_io import drive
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
        return await drive(scan_merge(self, sys.modules[__name__], bars))

    async def extend_calendar(self, oldest):
        return await drive(scan_extend_calendar(self, sys.modules[__name__], oldest))

    async def older(self, needed):
        return await drive(scan_older(self, needed))
