from datetime import datetime
from types import SimpleNamespace
import unittest
from unittest.mock import AsyncMock, patch

from app.monitor_sessions import SessionWindow, ZONES
from app.scan_calendar import annotate, latest_intraday_close
from app.scan_service import ScanService
from app.scan_session_data import extended_bars, session_values, us_segments


def et(value):
    return int(datetime.fromisoformat(value).replace(tzinfo=ZONES['US']).timestamp())


def candle(value, label='end', price=5):
    return dict(time=et(value),open=price,high=price,low=price,close=price,volume=1,bar_label=label)


class SessionDataTests(unittest.TestCase):
    days = {'2026-11-27':'MORNING', '2026-11-30':'WHOLE'}

    def test_boundary_labels_and_overnight_exchange_day(self):
        bars = [candle('2026-11-27T13:00'),candle('2026-11-27T13:05'),candle('2026-11-27T17:05'),
                candle('2026-11-29T20:05'),candle('2026-11-30T04:00'),candle('2026-11-30T04:05'),
                candle('2026-11-30T09:30'),candle('2026-11-30T09:35')]
        rows = extended_bars(bars,'5m',us_segments(self.days,'all'),et('2026-11-30T09:32'))
        self.assertEqual([r['session'] for r in rows],['regular','post','overnight','overnight','pre','pre','regular'])
        self.assertEqual((rows[2]['calendar_date'],rows[2]['trade_date']),('2026-11-29','2026-11-30'))
        self.assertFalse(rows[-1]['confirmed'])
        self.assertEqual(len(extended_bars(bars,'5m',us_segments(self.days,'extended'),et('2026-12-01'))),5)

    def test_early_close_hourly_aggregation_starts_new_post_session(self):
        bars = [candle('2026-11-27T10:30'),candle('2026-11-27T11:30'),candle('2026-11-27T12:30'),
                candle('2026-11-27T13:00'),candle('2026-11-27T14:00',price=12)]
        rows = extended_bars(bars,'240m',us_segments(self.days,'extended'),et('2026-11-27T14:15'),aggregate=True)
        self.assertEqual([(r['session'],r['close'],r['volume']) for r in rows],[('regular',5,4),('post',12,1)])
        incomplete=extended_bars(bars[:1]+bars[2:],'240m',us_segments(self.days,'extended'),et('2026-11-27T14:15'),aggregate=True)
        self.assertEqual([r['session'] for r in incomplete],['post'])
        self.assertEqual(rows[0]['close_time'],rows[1]['open_time'])
        self.assertTrue(rows[0]['confirmed'])
        self.assertFalse(rows[1]['confirmed'])

    def test_filter_removes_previous_session_and_old_custom_window_signals(self):
        bars = [candle('2026-11-27T13:00'),candle('2026-11-30T07:00'),candle('2026-11-30T07:05'),
                candle('2026-11-30T07:10')]
        now = et('2026-11-30T07:07')
        rows = extended_bars(bars,'5m',us_segments(self.days,'extended'),now)
        window = SessionWindow(et('2026-11-30T07:00'),et('2026-11-30T07:08'),'extended','2026-11-30',et('2026-11-30T07:08'))
        self.assertEqual(session_values(rows,rows,window,'5m',now),rows[2:])
        self.assertEqual(session_values(rows,rows,window,'1d',now),[])

    def test_fixed_weekly_close_with_early_close(self):
        now = et('2026-11-27T13:00')
        window = SessionWindow(et('2026-11-27T09:30'),now,'regular','2026-11-27',now+60)
        rows = annotate([candle('2026-11-23T00:00')],'US.AAPL','1w',self.days,now)
        self.assertEqual(session_values(rows,rows,window,'1w',now),rows)

    def test_after_close_rechecks_only_the_selected_trade_day_final_bar(self):
        from app.monitor_sessions import active_session
        cn=lambda clock:int(datetime.fromisoformat('2026-11-30T'+clock).replace(tzinfo=ZONES['CN']).timestamp())
        now=cn('18:05')
        window=active_session({'session_windows':{'CN':[dict(start='18:00',end='19:00',basis='close')]}},'CN',now,'WHOLE')
        def value(clock,confirmed=True):
            return {'time':cn(clock)-300,'open_time':cn(clock)-300,'close_time':cn(clock),'confirmed':confirmed}
        values=[value('14:55'),value('15:00')]
        self.assertEqual(session_values(values,values,window,'5m',now),[values[-1]])
        self.assertEqual(session_values([value('15:00',False)],[],window,'1w',now),[])
        us_now=et('2026-11-27T16:30')
        post=active_session({'session_windows':{'US':[dict(start='16:00',end='20:00')]}},'US',us_now,'MORNING')
        weekly=annotate([candle('2026-11-23T00:00')],'US.AAPL','1w',self.days,us_now)
        self.assertEqual(session_values(weekly,weekly,post,'1w',us_now),weekly)
        self.assertEqual(post.close_for('5m'),None)

    def test_mainland_shortened_session_review_uses_real_period_close(self):
        from app.monitor_sessions import active_session
        cn=lambda local:int(datetime.fromisoformat(local).replace(tzinfo=ZONES['CN']).timestamp())
        now=cn('2026-11-30T18:05')
        close=cn('2026-11-30T11:30')
        days={'2026-11-27':'WHOLE','2026-11-30':'MORNING','2026-12-01':'WHOLE'}
        window=active_session({'session_windows':{'CN':[dict(start='17:00',end='19:00',basis='close')]}},'CN',now,'MORNING')
        for period,stamp,should_match in [('5m','2026-11-30T11:25',True),('1d','2026-11-30T00:00',True),
                                          ('1w','2026-11-30T00:00',False),('1mo','2026-11-02T00:00',True)]:
            with self.subTest(period=period):
                rows=annotate([{'time':cn(stamp)}],'SH.600000',period,days,now)
                self.assertEqual(bool(session_values(rows,rows,window,period,now)),should_match)
                if should_match:self.assertEqual(rows[-1]['close_time'],close)
        self.assertEqual(latest_intraday_close('SH.600000','5m',days,now),close)


class SessionFetchTests(unittest.IsolatedAsyncioTestCase):
    def service(self, rows, now):
        self.main = SimpleNamespace(connect_db=None, market_data=SimpleNamespace(provider=SimpleNamespace(source_id='opend')),
                                    bars=AsyncMock(return_value={'bars':rows}),sync_state=lambda key:(3,now,now))
        svc = ScanService(self.main,None)
        svc.calendar = SimpleNamespace(days=lambda symbol:{'2026-11-30':'WHOLE'})
        return svc

    async def test_history_request_mode_and_freshness(self):
        now = et('2026-11-30T07:08')
        svc = self.service([candle('2026-11-30T07:05')],now)
        with patch('app.scan_service.time.time',return_value=now):
            rows = await svc.load('US.AAPL','5m',mode='extended',session_end=now+30)
        self.assertEqual(rows[-1]['session'],'pre')
        self.main.bars.assert_awaited_once_with('US.AAPL','5m','extended',2,10000,False)
        self.main.bars.reset_mock()
        self.main.bars.return_value={'bars':[candle('2026-11-30T16:00')]}
        with patch('app.scan_service.time.time',return_value=et('2026-11-30T16:10')):
            with self.assertRaisesRegex(ValueError,'缺失或延迟'):
                await svc.load('US.AAPL','5m',mode='extended')
        self.assertEqual([c.args[-1] for c in self.main.bars.await_args_list],[False,True])

    async def test_overnight_request_and_deadline(self):
        now = et('2026-11-29T21:08')
        svc = self.service([candle('2026-11-29T21:05')],now)
        with patch('app.scan_service.time.time',return_value=now):
            rows = await svc.load('US.AAPL','5m',mode='all',session_end=now+30)
            with self.assertRaisesRegex(ValueError,'结束时间'):
                await svc.load('US.AAPL','5m',mode='all',session_end=now)
        self.main.bars.assert_awaited_once_with('US.AAPL','5m','all',2,10000,False)
        self.assertEqual(rows[-1]['session_date'],'2026-11-30:overnight')
        self.main.market_data.provider.overnight=False
        with self.assertRaisesRegex(ValueError,'未启用'):
            await svc.load('US.AAPL','5m',mode='all')

    async def test_close_slot_refreshes_yesterdays_daily_bar(self):
        now = et('2026-11-30T16:00')
        previous = candle('2026-11-27T00:00')
        today = candle('2026-11-30T00:00')
        svc = self.service([],now)
        svc.calendar = SimpleNamespace(days=lambda symbol:SessionDataTests.days)
        self.main.bars.side_effect=[{'bars':[previous]},{'bars':[previous,today]}]
        with patch('app.scan_service.time.time',return_value=now):
            rows = await svc.load('US.AAPL','1d',session_end=now+60)
        self.assertEqual(rows[-1]['close_time'],now)
        self.assertTrue(rows[-1]['confirmed'])
        self.assertEqual([c.args[-1] for c in self.main.bars.await_args_list],[False,True])

    async def test_post_close_refresh_missing_today_and_rejects_stale_tail(self):
        now=et('2026-11-30T17:20')
        yesterday=candle('2026-11-27T00:00')
        svc=self.service([yesterday],now)
        svc.calendar=SimpleNamespace(days=lambda symbol:SessionDataTests.days)
        with patch('app.scan_service.time.time',return_value=now),self.assertRaisesRegex(ValueError,'收盘行情'):
            await svc.load('US.AAPL','1d',session_end=now+60,review_close=et('2026-11-30T16:00'))
        self.assertEqual([c.args[-1] for c in self.main.bars.await_args_list],[False,True])
