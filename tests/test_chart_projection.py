import unittest
from datetime import date, datetime
from zoneinfo import ZoneInfo

from app.chart_projection import chart_grid


def local_grid(days, market, period, mode='regular', label='end'):
    zone = ZoneInfo('Asia/Shanghai' if market == 'CN' else 'America/New_York')
    stamps = chart_grid(days, market, period, mode, label, date.fromisoformat(min(days)))
    return [datetime.fromtimestamp(stamp, zone).isoformat(timespec='minutes') for stamp in stamps]


class ChartProjectionTests(unittest.TestCase):
    def test_cn_hourly_skips_lunch_weekend_and_unlisted_holiday(self):
        days = {'2025-04-03': 'WHOLE', '2025-04-07': 'WHOLE'}
        grid = local_grid(days, 'CN', '60m')
        self.assertEqual([v[11:16] for v in grid[:4]], ['10:30','11:30','14:00','15:00'])
        self.assertEqual(grid[4], '2025-04-07T10:30+08:00')
        self.assertEqual(local_grid(days, 'CN', '1d'), ['2025-04-07T00:00+08:00'])
        self.assertEqual(local_grid(days, 'CN', '240m'), ['2025-04-07T00:00+08:00'])

    def test_us_regular_half_day_and_dst(self):
        days = {'2025-03-07':'MORNING', '2025-03-10':'WHOLE'}
        grid = local_grid(days, 'US', '60m')
        self.assertEqual(grid[3:5], ['2025-03-07T13:00-05:00', '2025-03-10T10:30-04:00'])
        self.assertEqual(grid[-1], '2025-03-10T16:00-04:00')

    def test_us_overnight_belongs_to_following_trading_day(self):
        days = {'2025-03-07':'WHOLE','2025-03-10':'WHOLE'}
        grid = local_grid(days, 'US', '120m', 'all', 'start')
        self.assertIn('2025-03-09T20:00-04:00', grid)
        self.assertNotIn('2025-03-07T20:00-05:00', grid)
        self.assertNotIn('2025-03-09T20:00-04:00', local_grid(days, 'US', '120m', 'extended', 'start'))

    def test_week_and_month_skip_current_bucket_and_use_first_open_day(self):
        days = {'2026-12-30':'WHOLE', '2026-12-31':'WHOLE', '2027-01-04':'WHOLE', '2027-01-05':'WHOLE'}
        for period in ('1w','1mo'):
            self.assertEqual(local_grid(days,'CN',period), ['2027-01-04T00:00+08:00'])


    def test_chart_endpoint_uses_selected_calendar_and_history_route(self):
        from types import SimpleNamespace
        from fastapi import FastAPI
        from fastapi.testclient import TestClient
        from app.radar import install

        class Feeds:
            def for_market(self, symbol, capability):
                if capability == 'trading_days':
                    return SimpleNamespace(provider=SimpleNamespace(trading_days_between=lambda *_: {'2025-03-07':'WHOLE','2025-03-10':'WHOLE'}))
                if capability == 'history':
                    return SimpleNamespace(provider=SimpleNamespace(overnight=False))
                raise AssertionError(capability)

        app = FastAPI()
        install(app, None, None, external=Feeds(), opend_radar=object())
        client = TestClient(app)
        query = dict(symbol='US.AAPL',period='60m',mode='all',day='2025-03-07',label='start')
        result = client.get('/api/chart/time-grid', params=query)
        self.assertEqual(result.status_code, 200, result.text)
        stamps = result.json()['times']
        self.assertEqual(datetime.fromtimestamp(stamps[0],ZoneInfo('America/New_York')).hour, 4)
        self.assertEqual(len(stamps),len(set(stamps)))
        self.assertEqual(client.get('/api/chart/time-grid',params={**query,'period':'9x'}).status_code,422)
