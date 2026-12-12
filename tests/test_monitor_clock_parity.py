import importlib.util
import os
import unittest
from dataclasses import astuple
from datetime import datetime, timezone
from pathlib import Path
from unittest.mock import patch
from zoneinfo import ZoneInfo

from app import monitor_sessions, scan_service


def reference(source):
    if not (root := os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')):
        raise unittest.SkipTest('requires the frozen monitor clock')
    name=source.__name__.split('.')[-1]
    spec=importlib.util.spec_from_file_location('app._reference_'+name,Path(root)/'app'/(name+'.py'))
    module=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def outcome(service, monitor, market, now, kind, previous):
    windows=service.windows_for(monitor,market,now,kind,previous)
    active=[service.active_session(monitor,market,now,kind,slot,previous) for slot in (False,True)]
    return ([astuple(w) for w in windows], [astuple(w) if w else None for w in active], service.fixed_now(monitor,market,now,kind))


class MonitorClockParityTests(unittest.TestCase):
    def test_empty_clock_results_do_not_retry_zoneinfo(self):
        config = {'timezone':'America/New_York', 'weekdays':[4], 'times':['16:00']}
        now = datetime(2026, 11, 27, 12, tzinfo=ZoneInfo(config['timezone'])).timestamp()
        with patch('zoneinfo.ZoneInfo', side_effect=AssertionError('unexpected fallback')):
            self.assertIsNone(scan_service.schedule_slot(config, now))
            self.assertFalse(monitor_sessions.fixed_now({'schedule':config}, 'US', now, 'WHOLE'))
            self.assertEqual(monitor_sessions.windows_for({}, 'US', now, None), [])
            self.assertIsNone(monitor_sessions.active_session({}, 'US', now, None))

    def test_half_day_closing_probe_and_period_policy_on_both_clocks(self):
        monitor = {'session_windows':{'US':[{'start':'09:30', 'end':'16:30'}]}}
        close = datetime(2026, 11, 27, 13, tzinfo=monitor_sessions.ZONES['US']).timestamp()
        for native in (monitor_sessions._native_windows, None):
            with patch.object(monitor_sessions, '_native_windows', native):
                before = monitor_sessions.active_session(monitor, 'US', close+59, 'MORNING', True)
                after = monitor_sessions.active_session(monitor, 'US', close+60, 'MORNING', True)
                self.assertEqual((before.mode, before.end, before.deadline), ('regular', close, close+60))
                self.assertEqual((after.mode, after.close_for('1d')), ('extended', close))
                self.assertIsNone(after.close_for('5m'))
        review = monitor_sessions.SessionWindow(close, close+60, 'regular', '2026-11-27', close+60, close)
        self.assertEqual(review.close_for('5m'), close)

    def test_load_options_read_review_close_once(self):
        from nasmarket_scan_native import ScanExecution
        from types import SimpleNamespace
        from unittest.mock import Mock
        session = SimpleNamespace(mode='regular', deadline=191, close_for=Mock(side_effect=[131]))
        self.assertEqual(ScanExecution.load_options(session, '5m'),
                         {'mode':'regular', 'session_end':191, 'review_close':131})
        session.close_for.assert_called_once_with('5m')

    def test_sessions_deadlines_and_legacy_close_schedules(self):
        ref=reference(monitor_sessions)
        for market,zone in [('CN','Asia/Shanghai'),('US','America/New_York')]:
            schedule={'schedule':{'timezone':zone,'weekdays':list(range(7)), 'times':['09:30','11:30','13:00','15:00','15:05','16:00','16:05']}}
            choices = [schedule,{**schedule,'session_windows':{}},
                       {**schedule,'session_windows':{market:[{'start':'09:30','end':'16:00'}]}}]
            for tz in ('America/New_York','Asia/Shanghai') if market=='US' else ('Asia/Shanghai',):
                choices.extend([{**schedule,'session_windows':{market:[{'start':a,'end':b,'timezone':tz}]}}
                                for a,b in [('18:00','08:15'),('03:15','12:21'),('12:45','22:15')]] if market=='US' else
                               [{**schedule,'session_windows':{market:[{'start':'17:03','end':'21:17','basis':'close'}]}}])
            for config in choices:
                for day in ('2026-03-08','2026-03-09','2026-07-06','2026-11-01','2026-11-02','2026-11-27'):
                    base=datetime.fromisoformat(day).replace(tzinfo=ZoneInfo(zone)).timestamp()
                    for minutes in (-1,0,240,570,690,780,900,905,960,965,1020,1200):
                        now=base+minutes*60
                        for kind,previous in ((None,False),('WHOLE',False),('MORNING',True),('AFTERNOON',False)):
                            expected=outcome(ref,config,market,now,kind,previous)
                            with patch.multiple(monitor_sessions,_native_windows=None,_native_fixed=None):
                                self.assertEqual(outcome(monitor_sessions,config,market,now,kind,previous),expected)
                            self.assertEqual(outcome(monitor_sessions,config,market,now,kind,previous),expected,
                                             (market,config,day,minutes,kind,previous))

    def test_previous_and_next_slots_including_gap_fold_and_midnight(self):
        ref=reference(scan_service)
        for zone in ('America/New_York','Asia/Shanghai','Europe/Berlin','Australia/Lord_Howe','UTC'):
            for iso in ('1969-12-31','2026-03-08','2026-03-29','2026-04-05','2026-10-04','2026-10-25','2026-11-01'):
                base=datetime.fromisoformat(iso).replace(tzinfo=timezone.utc).timestamp()
                for weekdays in ([0,1,2,3,4],[6],list(range(7))):
                    cfg={'timezone':zone,'times':['00:00','01:30','02:30','15:05','23:59'],'weekdays':weekdays}
                    for h in (0,1,2,5,6,7,11,14,18,23):
                        for fraction in (-.00000024,.125):
                            now=base+h*3600+fraction
                            for upcoming in (False,True):
                                expected=ref.schedule_slot(cfg,now,upcoming)
                                with patch.object(monitor_sessions,'_native_slot',None):
                                    self.assertEqual(scan_service.schedule_slot(cfg,now,upcoming),expected)
                                self.assertEqual(scan_service.schedule_slot(cfg,now,upcoming),expected,(zone,iso,h,upcoming))

    def test_legacy_window_spellings_and_invalid_schedules(self):
        sessions=reference(monitor_sessions)
        jobs=reference(scan_service)
        now=datetime(2026,3,9,14,30,tzinfo=timezone.utc).timestamp()
        def result(call):
            try:
                return call()
            except (ValueError,KeyError,TypeError,OverflowError) as error:
                return type(error),str(error)
        for start,end in [('9:30','16:05'),(' ０９:３１','15:00'),('24:12','33:05'),('9','10:00'),('x:y','12:15'),('0:7:2','12:18')]:
            for zone in ('UTC','Asia/Shanghai','America/New_York','Missing/Test'):
                cfg={'session_windows':{'US':[{'start':start,'end':end,'timezone':zone}]},
                     'schedule':{'timezone':'America/New_York','times':['16:00'],'weekdays':[0]}}
                for previous in (True,False):
                    self.assertEqual(result(lambda:outcome(monitor_sessions,cfg,'US',now,'MORNING',previous)),
                                     result(lambda:outcome(sessions,cfg,'US',now,'MORNING',previous)))
        for times in (['9:30'],['０９:３０'],['2330'],['25:00'],['bad'],[]):
            cfg={'times':times,'weekdays':list(range(7)),'timezone':'UTC'}
            for upcoming in (True,False):
                self.assertEqual(result(lambda:scan_service.schedule_slot(cfg,now,upcoming)),
                                 result(lambda:jobs.schedule_slot(cfg,now,upcoming)))
        for scope in ({},{'market':'US'},{'kind':'symbols','symbols':['US.A','HK.7']},{'kind':'members','symbols':['us.A']},
                      {'kind':'groups','groups':['CN:g','US:g']},{'kind':'groups','groups':['HK:g','US:g']}):
            self.assertEqual(monitor_sessions.scope_markets(scope),sessions.scope_markets(scope))
