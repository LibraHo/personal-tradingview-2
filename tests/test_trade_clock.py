"""Exchange time is local to New York even when the server runs in UTC."""
from datetime import datetime
from math import isinf
from unittest import TestCase
from unittest.mock import patch

from app.trading import TradeError, _option_expired, quote_age_seconds


class TradeClock(TestCase):
    def test_age_across_zone_changes_and_missing_quotes(self):
        for value, utc in [
            ('2026-03-06 09:30:00', '2026-03-06T14:30:00Z'),
            ('2026-03-09 09:30:00', '2026-03-09T13:30:00Z'),
            ('2026-11-01 01:15:00', '2026-11-01T05:15:00Z'),
            ('2026-11-02T09:30:00-05:00', '2026-11-02T14:30:00Z'),
            ('2026-11-02T09:30:00.314159', '2026-11-02T14:30:00.314159Z'),
        ]:
            now = datetime.fromisoformat(utc.replace('Z', '+00:00')).timestamp() + 5
            with self.subTest(value=value), patch('time.time', return_value=now):
                self.assertEqual(quote_age_seconds(value), 5)
                self.assertEqual(quote_age_seconds(utc), 5)
        for invalid in (None, '', '未知', '2026-02-29 10:00:00', '2026-04-12 09:67:90'):
            self.assertTrue(isinf(quote_age_seconds(invalid)))

    def test_option_expiry(self):
        self.assertTrue(_option_expired('2001-01-01'))
        self.assertFalse(_option_expired('2099-12-31'))
        for invalid in (None, '0000-01-02', '2027-02-29', '20270101'):
            with self.assertRaisesRegex(TradeError, '无法确认期权到期日'):
                _option_expired(invalid)
