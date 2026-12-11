import os
import unittest
from unittest.mock import patch

from app.entry_urls import event_chart_url, https_origin, matches_browser_origin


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

    def test_configuration_excludes_non_https_credentials_and_malformed_ports(self):
        for value in ('http://host','https://user:pass@host','https://market:wrong','https://[bad'):
            with self.subTest(value=value), patch.dict(os.environ, {'PUBLIC_TRADING_URL':value}):
                self.assertEqual(https_origin('PUBLIC_TRADING_URL'),'')
