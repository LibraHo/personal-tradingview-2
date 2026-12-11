from datetime import datetime
from types import SimpleNamespace
from unittest import IsolatedAsyncioTestCase

from app.monitor_sessions import ZONES, active_session, validate_windows
from app.scan_service import ScanService, validate_schedule


def beijing(clock):
    return datetime.fromisoformat(clock).replace(tzinfo=ZONES['CN']).timestamp()


def windows(start,end,zone='Asia/Shanghai'):
    row={'start':start,'end':end}
    if zone:
        row['timezone']=zone
    return {'US':[row]}


class BeijingWindowsTests(IsolatedAsyncioTestCase):
    def test_winter_summer_midnight_and_year_boundary(self):
        custom={'session_windows':validate_windows(windows('22:45','02:15'))}
        for date,following,mode in [('2026-12-31','2027-01-01','regular'),
                                    ('2026-07-06','2026-07-07','regular')]:
            start=beijing(date+' 22:45')
            end=beijing(following+' 02:15')
            self.assertIsNone(active_session(custom,'US',start-1,'WHOLE'))
            self.assertIsNone(active_session(custom,'US',end,'WHOLE'))
            window=active_session(custom,'US',end-1,'WHOLE')
            self.assertEqual((window.start,window.end,window.trade_day,window.mode),(start,end,date,mode))
        # 22:15 Beijing is premarket during US standard time, regular during daylight time.
        both={'session_windows':windows('22:00','23:00')}
        self.assertEqual(active_session(both,'US',beijing('2026-12-03 22:15'),'WHOLE').mode,'extended')
        self.assertEqual(active_session(both,'US',beijing('2026-07-06 22:15'),'WHOLE').mode,'regular')

    def test_overnight_holidays_and_early_close(self):
        review={'session_windows':windows('08:30','10:00')}
        self.assertIsNone(active_session(review,'US',beijing('2026-11-30 09:15'),None))
        self.assertIsNone(active_session(review,'US',beijing('2026-11-28 09:15'),'WHOLE'))
        monday=active_session(review,'US',beijing('2026-11-30 09:15'),'WHOLE')
        self.assertEqual((monday.trade_day,monday.mode),('2026-11-30','all'))
        half={'session_windows':windows('01:00','04:00')}
        self.assertEqual(active_session(half,'US',beijing('2026-11-28 01:59'),'MORNING').mode,'regular')
        post=active_session(half,'US',beijing('2026-11-28 02:00'),'MORNING')
        self.assertEqual((post.mode,post.regular_close),('extended',beijing('2026-11-28 02:00')))
        # Default and market-native regular preset both end at the exchange early close.
        for monitor in ({},{'session_windows':windows('09:30','16:00',None)}):
            self.assertIsNone(active_session(monitor,'US',beijing('2026-11-28 02:00'),'MORNING'))

    async def test_saturday_beijing_fixed_close_on_friday_exchange_date(self):
        service=ScanService(SimpleNamespace(connect_db=None),None)
        service.calendar=SimpleNamespace(days=lambda _: {'2026-12-04':'WHOLE'})
        monitor={'plan':{'scope':{'market':'US'}},'schedule':validate_schedule({
            'kind':'daily','times':['05:00'],'timezone':'Asia/Shanghai','weekdays':[5]})}
        close=beijing('2026-12-05 05:00')
        self.assertTrue((await service.monitor_due(monitor,close))[0])
        self.assertFalse((await service.monitor_due(monitor,close+60))[0])
        self.assertFalse((await service.monitor_due(monitor,beijing('2026-12-04 05:00')))[0])
        self.assertEqual((await service.monitor_session(monitor,'US',close,True)).trade_day,'2026-12-04')

    def test_native_custom_preserved_and_mixed_zone_rejected(self):
        legacy={'session_windows':windows('07:00','08:00',None)}
        for start,end in [('2026-07-06 19:00','2026-07-06 20:00'),('2026-12-03 20:00','2026-12-03 21:00')]:
            session=active_session(legacy,'US',beijing(start),'WHOLE')
            self.assertEqual((session.start,session.end),(beijing(start),beijing(end)))
        mixed=windows('20:00','22:00')
        mixed['US'].append({'start':'04:00','end':'09:00'})
        for invalid in [mixed,windows('18:00','19:00','UTC')]:
            with self.assertRaises(ValueError):
                validate_windows(invalid)
