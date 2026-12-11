import unittest
from datetime import datetime
from types import SimpleNamespace
from unittest.mock import Mock

from app.monitor_sessions import ZONES, validate_windows
from app.scan_service import ScanService, validate_schedule


def timestamp(market, local_clock):
    return datetime.fromisoformat(local_clock).replace(tzinfo=ZONES[market]).timestamp()


def windows(market, *intervals):
    return {market:[dict(start=start,end=end) for start,end in intervals]}


class MonitorSessions(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.service = ScanService(SimpleNamespace(connect_db=None),None)
        self.days = Mock(return_value={'2026-11-23':'WHOLE','2026-11-24':'WHOLE','2026-11-27':'MORNING'})
        self.service.calendar = SimpleNamespace(days=self.days)

    def test_list_state_uses_only_local_clock_and_fresh_calendar_cache(self):
        monitor={'enabled':True,'plan':{'scope':{'kind':'symbols','market':'US'}}}
        friday=timestamp('US','2026-11-27 14:30')
        self.assertEqual(self.service.schedule_state(monitor,friday,{}),'calendar_pending')
        key=('US',self.service.feed_identity(),'2026-11-27')
        self.service.session_calendars[key]=(friday+100,{},None)
        self.assertEqual(self.service.schedule_state(monitor,friday,{}),'market_closed')
        self.service.session_calendars[key]=(friday+100,{'2026-11-27':'MORNING'},None)
        self.assertEqual(self.service.schedule_state(monitor,friday,{}),'outside_session')
        self.service.session_calendars[key]=(friday+100,{'2026-11-27':'WHOLE'},None)
        self.assertEqual(self.service.schedule_state(monitor,friday,{}),'waiting')
        self.assertEqual(self.service.schedule_state(monitor,friday+101,{}),'calendar_pending')
        self.assertEqual(self.service.schedule_state(monitor,timestamp('US','2026-11-28 10:00'),{}),'outside_session')
        self.assertEqual(self.service.schedule_state({**monitor,'enabled':False},friday,{}),'paused')
        self.days.assert_not_called()

    async def due(self,market,clock,session_windows=None,schedule=None,**fields):
        monitor={'enabled':True,'plan':{'scope':{'kind':'symbols','market':market}},**fields}
        if session_windows is not None:
            monitor['session_windows']=session_windows
        if schedule:
            monitor['schedule']=validate_schedule({'kind':'daily','timezone':ZONES[market].key,'times':[schedule]})
        return (await self.service.monitor_due(monitor,timestamp(market,clock)))[0]

    def test_invalid_ranges_and_normalized_input(self):
        for invalid in (windows('HK',('09:30','11:30')),windows('CN',('18:00','21:00')),
                        windows('CN',('23:00','04:00')),windows('US',('09:00','09:00')),
                        windows('US',('22:00','05:00'),('04:00','06:00')),{'US':[]},
                        {'CN':[{'start':'9:30','end':'09:40'}]}):
            with self.subTest(invalid=invalid),self.assertRaises(ValueError):
                validate_windows(invalid)
        ordered=windows('US',('04:00','09:30'),('09:30','16:00'),('20:00','04:00'))
        self.assertEqual(validate_windows({'US':list(reversed(ordered['US']))}),ordered)

    async def test_cn_evening_break_weekend_and_half_day_use_exchange_windows(self):
        broad=windows('CN',('09:00','22:00'))
        for clock in ['2026-11-23 08:59','2026-11-23 12:00','2026-11-23 15:01','2026-11-23 21:00','2026-11-28 10:00']:
            self.assertFalse(await self.due('CN',clock,broad,trading_only=False,force_run=True))
        self.days.assert_not_called()
        self.assertTrue(await self.due('CN','2026-11-23 09:35',broad))
        self.assertFalse(await self.due('CN','2026-11-27 13:01',broad))
        self.assertFalse(await self.due('CN','2026-11-26 10:00',broad))
        count=self.days.call_count
        for minute in (1,2,3):
            self.assertFalse(await self.due('CN',f'2026-11-26 10:0{minute}',broad))
        self.assertEqual(self.days.call_count,count)

    async def test_overnight_uses_next_exchange_date_and_daylight_saving(self):
        custom=windows('US',('20:00','04:00'),('04:00','09:30'))
        for clock,allowed in [('2026-11-22 20:00',True),('2026-11-23 03:00',True),('2026-11-23 04:30',True),
                              ('2026-11-23 09:30',False),('2026-11-25 21:00',False),('2026-11-27 20:00',False)]:
            with self.subTest(clock=clock):
                self.assertEqual(await self.due('US',clock,custom),allowed)
        self.days.return_value={'2026-07-06':'WHOLE'}
        session=await self.service.monitor_session({'session_windows':custom},'US',timestamp('US','2026-07-05 20:01'))
        self.assertEqual(session.trade_day,'2026-07-06')
        self.assertEqual(session.mode,'all')
        self.assertEqual(session.start,timestamp('US','2026-07-05 20:00'))

    async def test_close_review_opt_in_and_calendar(self):
        custom={'CN':[{'start':'15:05','end':'22:00','basis':'close'}]}
        self.assertEqual(validate_windows(custom),custom)
        self.assertFalse(await self.due('CN','2026-11-23 18:00'))
        self.assertTrue(await self.due('CN','2026-11-23 18:00',custom,'18:00'))
        self.assertFalse(await self.due('CN','2026-11-26 18:00',custom))
        self.assertFalse(await self.due('CN','2026-11-28 18:00',custom))
        for day,close in [('2026-11-23','15:00'),('2026-11-27','11:30')]:
            session=await self.service.monitor_session({'session_windows':custom},'CN',timestamp('CN',day+' 15:30'))
            self.assertEqual(session.regular_close,timestamp('CN',day+' '+close))
            self.assertEqual(session.mode,'regular')

    async def test_fixed_close_minute_and_early_close_legacy_mapping(self):
        regular=windows('US',('09:30','16:00'))
        for selected in (None,regular):
            self.assertFalse(await self.due('US','2026-11-27 13:20',selected))
            self.assertTrue(await self.due('US','2026-11-27 13:00:58',selected,'16:00'))
            self.assertFalse(await self.due('US','2026-11-27 13:01',selected,'16:00'))
        self.assertTrue(await self.due('US','2026-11-27 13:00',None,'16:05'))
        self.assertFalse(await self.due('US','2026-11-27 16:05',None,'16:05'))
        post=windows('US',('16:00','20:00'))
        self.assertTrue(await self.due('US','2026-11-27 16:01',post))
        self.assertFalse(await self.due('US','2026-11-27 17:01',post))
        self.assertTrue(await self.due('US','2026-11-24 20:00',post,'20:00'))

    async def test_fixed_start_waits_for_slot_and_can_finish_during_trigger_window(self):
        self.assertFalse(await self.due('CN','2026-11-23 10:01',None,'10:00',force_run=True))
        monitor={'schedule':validate_schedule({'kind':'daily','times':['10:00']})}
        trigger=timestamp('CN','2026-11-23 10:00')
        self.assertIsNotNone(await self.service.monitor_session(monitor,'CN',trigger,True,valid_at=trigger+3600))
        self.assertIsNone(await self.service.monitor_session(monitor,'CN',trigger,True,valid_at=timestamp('CN','2026-11-23 13:01')))
