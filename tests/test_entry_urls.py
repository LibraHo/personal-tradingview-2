import os
import unittest
from unittest.mock import patch

from app.entry_urls import event_chart_url, https_origin, matches_browser_origin, trading_url


class EntryUrlTests(unittest.TestCase):
    def test_chart_link_uses_only_explicit_public_gateway(self):
        with patch.dict(os.environ, {'TRADING_URL':'https://192.168.1.2:8443','PUBLIC_TRADING_URL':''}):
            self.assertEqual(event_chart_url('US.AAPL','1d'), '/chart?symbol=US.AAPL&period=1d')
            self.assertEqual(event_chart_url('US.AAPL','5m','all'), '/chart?symbol=US.AAPL&period=5m&mode=all')
            os.environ['PUBLIC_TRADING_URL']='https://quotes.example.test:9443/trade'
            self.assertEqual(event_chart_url('US.AAPL','1d'), 'https://quotes.example.test:9443/chart?symbol=US.AAPL&period=1d')
            self.assertTrue(matches_browser_origin('https://quotes.example.test:9443','market:8443'))
            self.assertFalse(matches_browser_origin('https://unrelated.example.test','market:8443'))
            self.assertFalse(matches_browser_origin(None,'market:8443'))

    def test_trade_link_and_alerts_select_different_origins(self):
        with patch.dict(os.environ, {'TRADING_URL':'https://[::1]:8443/trade', 'PUBLIC_TRADING_URL':'https://Portal.TEST:443/path'}):
            self.assertEqual(trading_url('::1'), 'https://[::1]:8443/trade')
            self.assertEqual(trading_url('outside.test'), 'https://portal.test/trade')
            self.assertEqual(event_chart_url('US.A+B', '5m', 'extended'),
                             'https://portal.test/chart?symbol=US.A%2BB&period=5m&mode=extended')
            self.assertEqual(event_chart_url('SH.600000', '5m', 'all'),
                             'https://portal.test/chart?symbol=SH.600000&period=5m')
            os.environ['PUBLIC_TRADING_URL'] = ''
            self.assertIsNone(trading_url('outside.test'))

    def test_configuration_excludes_non_https_credentials_and_malformed_ports(self):
        for value in ('http://host','https://user:pass@host','https://market:wrong','https://[bad'):
            with self.subTest(value=value), patch.dict(os.environ, {'PUBLIC_TRADING_URL':value}):
                self.assertEqual(https_origin('PUBLIC_TRADING_URL'),'')
