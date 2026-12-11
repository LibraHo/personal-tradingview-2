"""Exercise the US calendar, extended bars and monitor selection with frozen V1."""
from datetime import datetime
import importlib
import json
import os
from pathlib import Path
import sys
from types import ModuleType
import unittest
from zoneinfo import ZoneInfo
from app import scan_session_data as current
from app.monitor_sessions import SessionWindow


def old():
    root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
    if not root:
        raise unittest.SkipTest('requires the frozen V1 scan sources')
    package=ModuleType('_v1_extended_reference')
    package.__path__=[str(Path(root)/'app')]
    sys.modules[package.__name__]=package
    return importlib.import_module(package.__name__+'.scan_session_data')


def outcome(fn,*args):
    try:
        # Detect JSON field order and numbers that changed from integer to float.
        return 'ok',json.dumps(fn(*args),ensure_ascii=False,allow_nan=False)
    except Exception as error:
        return type(error).__name__,str(error)


class ExtendedSessionReplay(unittest.TestCase):
    def test_grid_and_candle_replay(self):
        prior=old()
        days={'2026-03-07':'WHOLE','2026-03-08':'WHOLE','2026-03-09':'AFTERNOON',
              '2026-10-31':'CLOSED','2026-11-01':'WHOLE','2026-11-02':'WHOLE','2026-11-27':'MORNING'}
        stamp=lambda text:int(datetime.fromisoformat(text).replace(tzinfo=ZoneInfo('America/New_York')).timestamp())
        for mode in ['regular','extended','all']:
            spans=current.us_segments(days,mode)
            self.assertEqual(outcome(current.us_segments,days,mode),outcome(prior.us_segments,days,mode))
            for period in ['1m','5m','60m','120m','240m']:
                width=int(period[:-1])*60
                bars=[]
                for windows in spans.values():
                    for opening,closing,_ in windows:
                        for index,t in enumerate([opening-1,opening,opening+0.5,opening+width,opening+3600,closing-1,closing,closing+0.75]):
                            bars.append(dict(time=int(t) if t.is_integer() else t,bar_label='end' if index%2 else 'start',
                                             open=index,high=12-index,low=-index,close=float(index),
                                             volume=None if index==4 else index,turnover=index+0.1,extra={'tag':'原始值'}))
                # Corrections and reordered input preserve the first output position.
                bars.extend(reversed(bars[-9:]))
                for now in [stamp('2026-03-08T03:00'),stamp('2026-11-01T09:33'),stamp('2026-11-27T14:00'),stamp('2026-11-29T00:00')]:
                    for aggregate in [False,True]:
                        args=bars,period,spans,now,aggregate
                        self.assertEqual(outcome(current.extended_bars,*args),outcome(prior.extended_bars,*args),(mode,period,now,aggregate))
                for opening,closing,_ in list(spans.values())[-1]:
                    for t in [opening-1,opening,opening+width+119,opening+width+120,closing-1,closing,closing+59,closing+60]:
                        args=spans,t,period,mode
                        self.assertEqual(outcome(current.required_extended_close,*args),outcome(prior.required_extended_close,*args))

    def test_legacy_rows_and_session_selection(self):
        prior=old()
        for date in ['not-a-day','2026-03-09','20260309','2026-W09-3','0000-01-01','0001-01-01','2026- 3-01',42]:
            for kind in [None,'MORNING','WHOLE','other']:
                args={date:kind},'all'
                self.assertEqual(outcome(current.us_segments,*args),outcome(prior.us_segments,*args))
        stamp=1796050800
        base=dict(time=stamp,open=2,high=3,low=1,close=1.25)
        spans=current.us_segments({'2026-11-30':'WHOLE'},'all')
        for price in [None,True,'2.0',float('nan'),float('inf'),10**400]:
            for field in ['open','high','low','close']:
                args=[{**base,field:price}],'5m',spans,stamp,False
                self.assertEqual(outcome(current.extended_bars,*args),outcome(prior.extended_bars,*args))
        values=[dict(time=t,open_time=t,close_time=t+4,confirmed=t%2==0) for t in range(1,13)]
        for market_mode in ['regular','extended','all']:
            for regular_close in [None,12]:
                w=SessionWindow(3,12,market_mode,'2026-11-30',13,regular_close)
                for p in ['5m','1d','1w']:
                    for now in [2,3,7,11,12,13]:
                        for candles in [values,[]]:
                            args=values,candles,w,p,now
                            self.assertEqual(outcome(current.session_values,*args),outcome(prior.session_values,*args))
