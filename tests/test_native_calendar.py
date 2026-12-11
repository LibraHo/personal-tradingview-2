import json
import unittest
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo
from unittest.mock import patch

from app import main, scan_calendar as calendar

try:
    from nasmarket_scan_native import annotate_bars, session_fields
except ImportError:
    annotate_bars = session_fields = None


@unittest.skipUnless(annotate_bars, 'Rust session routines required')
class NativeCalendarTests(unittest.TestCase):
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
                                with patch.object(calendar,'_native_annotate',None):
                                    try:
                                        reference = calendar.annotate(bars,symbol,period,days,now)
                                    except ValueError as exc:
                                        with self.assertRaises(ValueError) as error:
                                            annotate_bars(bars,us,period,days,now)
                                        self.assertEqual(str(error.exception),str(exc))
                                        continue
                                with patch.object(calendar,'_native_annotate',annotate_bars):
                                    actual = calendar.annotate(bars,symbol,period,days,now)
                                self.assertEqual(json.dumps(actual), json.dumps(reference))
                                self.assertTrue(all('open_time' not in b for b in bars))

    def test_missing_dates_week_ending_and_fractional_input(self):
        zone = ZoneInfo('America/New_York')
        first = datetime(2026,11,23,9,30,tzinfo=zone)
        stamps = [int((first+timedelta(days=i)).timestamp()) for i in [0,1,7]]
        bars = [dict(time=t,bar_label='start') for t in stamps]
        days = {'2026-11-27':'MORNING','2026-11-30':'WHOLE'}
        for period in ['5m','1w','1mo']:
            expected = calendar._annotate_python(bars,'US.TEST',period,days,stamps[-1])
            actual = annotate_bars(bars,True,period,days,stamps[-1])
            self.assertEqual(json.dumps(actual),json.dumps(expected))
        self.assertIsNone(annotate_bars([{'time':stamps[-1]+.5}],True,'1m',days,stamps[-1]))
        with self.assertRaisesRegex(ValueError,'周期交易日历缺失'):
            annotate_bars(bars,True,'1w',{},stamps[-1])
