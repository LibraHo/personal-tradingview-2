"""Replay calendar pages and validated history cursor transitions against V1."""
from datetime import date, datetime, timezone
import importlib.util
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_history


def reference():
    root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires frozen V1')
    spec=importlib.util.spec_from_file_location('app._backfill_v1',Path(root,'app/scan_history.py'))
    old=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(old)
    return old


class ScanBackfillParity(unittest.IsolatedAsyncioTestCase):
    async def test_pages_before_cursor_and_empty_page_expansion(self):
        async def replay(module,aggregate,modern,kind):
            calls=[]
            before=100
            async def load(*args,**kwargs):
                calls.append((args,kwargs))
                chunk=[dict(time=t) for t in (110,99,99,101)] if kind=='some' else []
                return dict(bars=chunk,next_before=before if kind=='stuck' else before-5,has_more=kind!='ended',
                            stale=kind=='stale',series_revision='other' if kind=='revision' else 'fixture')
            app=SimpleNamespace(scope_for=lambda *a:'fixture')
            setattr(app,'older_history_page' if modern else 'older_bars',load)
            rows=module.ScanBars(app,'US.SPY','120m' if aggregate else '5m','regular','60m' if aggregate else '5m',aggregate,{},None)
            rows.cursor=before
            async def merge(chunk):
                calls.append(('merge',chunk))
                if kind=='merge-fails':raise RuntimeError('calendar unavailable')
            rows.merge=merge
            observations=[]
            for needed in (0,20,2000,100_000,3,4,5):
                try:result=await rows.older(needed)
                except Exception as exc:result=type(exc).__name__,str(exc)
                observations.append((result,rows.cursor,rows.has_more,rows.empty_pages))
                before=rows.cursor
            return observations,calls
        old=reference()
        for aggregate in (True,False):
            for modern in (True,False):
                for kind in ('some','stuck','ended','stale','revision','merge-fails','empty'):
                    self.assertEqual(await replay(old,aggregate,modern,kind),await replay(scan_history,aggregate,modern,kind))

    async def test_calendar_requests_and_partial_failure(self):
        async def replay(module,market,kind):
            calls=[]
            def calendar(symbol,start,end):
                calls.append((symbol,start,end))
                if kind=='second-fails' and len(calls)==2:raise ValueError('calendar failed')
                return {str(start):'WHOLE'}
            provider=SimpleNamespace()
            if kind!='unsupported':provider.trading_days_between=calendar
            app=SimpleNamespace(market_data=SimpleNamespace(for_market=lambda *a:SimpleNamespace(provider=provider)))
            series=module.ScanBars(app,market,'30m','regular','30m',False,{'2026-01-01':'WHOLE'},None)
            stamp=int(datetime(2022,6,1,3,tzinfo=timezone.utc).timestamp())
            try:result=await series.extend_calendar(stamp)
            except Exception as exc:result=type(exc).__name__,str(exc)
            return result,calls,series.days,series.calendar_start
        old=reference()
        for symbol in ('US.SPY','SH.600000'):
            for kind in ('complete','second-fails','unsupported'):
                self.assertEqual(await replay(old,symbol,kind),await replay(scan_history,symbol,kind))
