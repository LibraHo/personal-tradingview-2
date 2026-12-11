import json
import unittest
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo
import importlib.util
from pathlib import Path
import os

from app import main, scan_calendar as calendar

try:
    from nasmarket_scan_native import annotate_bars, session_fields
except ImportError:
    annotate_bars = session_fields = None


@unittest.skipUnless(annotate_bars, 'Rust session routines required')
class NativeCalendarTests(unittest.TestCase):
    def setUp(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:self.skipTest('requires frozen scan calendar')
        spec=importlib.util.spec_from_file_location('_v1_sessions',Path(root)/'app/scan_calendar.py')
        self.old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.old)

    def test_regular_sessions_against_zoneinfo(self):
        for us,zone in [(True,'America/New_York'),(False,'Asia/Shanghai')]:
            tz = ZoneInfo(zone)
            symbol = 'US.TEST' if us else 'SH.600000'
            for date in ['1990-04-15','2000-02-29','2024-03-10','2024-11-03','2024-11-29','2024-12-31']:
                midnight = datetime.fromisoformat(date).replace(tzinfo=tz)
                stamps = [int(midnight.timestamp())+minute*60 for minute in [0,90,120,180,215,240,569,570,600,690,720,780,900,960,1199,1200,1439]]
                for stamp in stamps:
                    local=datetime.fromtimestamp(stamp,tz)
                    minute=local.hour*60+local.minute
                    name='regular' if not us else ('overnight' if minute<240 or minute>=1200 else 'pre' if minute<570 else 'regular' if minute<960 else 'post')
                    trading=local.date()+timedelta(days=int(us and minute>=1200))
                    expected=(name,str(local.date()),str(trading))
                    self.assertEqual(session_fields(stamp,us),expected)
                    self.assertEqual(main.session_fields(stamp+0.125,symbol),expected)
                for kind in ['WHOLE','MORNING','AFTERNOON','CLOSED']:
                    days = {date:kind}
                    for period in ['1m','5m','60m','120m','240m','1d','1w','1mo']:
                        for label in ['start','end']:
                            bars = [dict(time=t,bar_label=label,fields={'x':1}) for t in stamps]
                            now = stamps[len(stamps)//2]
                            with self.subTest(zone=zone,date=date,period=period,kind=kind,label=label):
                                try:
                                    reference=self.old.annotate(bars,symbol,period,days,now)
                                except ValueError as exc:
                                    with self.assertRaises(ValueError) as error:
                                        calendar.annotate(bars,symbol,period,days,now)
                                    self.assertEqual(str(error.exception),str(exc))
                                    continue
                                actual=calendar.annotate(bars,symbol,period,days,now)
                                self.assertEqual(json.dumps(actual), json.dumps(reference))
                                self.assertTrue(all('open_time' not in b for b in bars))

    def test_missing_dates_week_ending_and_fractional_input(self):
        zone = ZoneInfo('America/New_York')
        first = datetime(2026,11,23,9,30,tzinfo=zone)
        stamps = [int((first+timedelta(days=i)).timestamp()) for i in [0,1,7]]
        bars = [dict(time=t,bar_label='start') for t in stamps]
        days = {'2026-11-27':'MORNING','2026-11-30':'WHOLE'}
        for period in ['5m','1w','1mo']:
            expected = self.old.annotate(bars,'US.TEST',period,days,stamps[-1])
            actual = annotate_bars(bars,True,period,days,stamps[-1])
            self.assertEqual(json.dumps(actual),json.dumps(expected))
        self.assertIsNone(annotate_bars([{'time':stamps[-1]+.5}],True,'1m',days,stamps[-1]))
        with self.assertRaisesRegex(ValueError,'周期交易日历缺失'):
            annotate_bars(bars,True,'1w',{},stamps[-1])

    def test_fractional_bars_lunch_half_days_and_special_periods(self):
        from collections import UserDict
        def observed(fn,*args):
            try:return fn(*args)
            except Exception as exc:return type(exc).__name__,str(exc)
        for symbol,zone in [('US.TEST','America/New_York'),('SH.600000','Asia/Shanghai')]:
            midnight=datetime(2025,3,10,tzinfo=ZoneInfo(zone)).timestamp()
            stamps=[midnight+m*60+0.375 for m in (400,570,571,689,690,750,780,781,850,959,960,1220)]
            for kind in ('WHOLE','MORNING','CLOSED'):
                days=UserDict({'2025-03-10':kind,'2025-03-11':'WHOLE'})
                for p in ('5m','240m','90m','0m','bad','1w','1mo'):
                    for label in ('start','end'):
                        rows=tuple(UserDict(time=t,bar_label=label) for t in stamps)
                        args=(rows,symbol,p,days,stamps[-1])
                        self.assertEqual(observed(calendar.annotate,*args),observed(self.old.annotate,*args))
                    for t in stamps:
                        args=(symbol,p,days,t)
                        self.assertEqual(observed(calendar.latest_intraday_close,*args),observed(self.old.latest_intraday_close,*args))
                for t in stamps:
                    args=(symbol,days,t)
                    self.assertEqual(observed(calendar.expected_day,*args),observed(self.old.expected_day,*args))
