import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient
from app import main


class CapitalApiTests(unittest.TestCase):
    def setUp(self):
        self.client=TestClient(main.app)
        self.addCleanup(self.client.close)

    def test_valid_symbols_use_opend_service(self):
        with patch.object(main.capital_service,'flow',return_value={'source':'moomoo OpenD','points':[]}) as read:
            response=self.client.get('/api/capital-flow?symbol=SH.600519&cycle=day')
            self.assertEqual(response.status_code,200)
            self.assertEqual(response.json()['source'],'moomoo OpenD')
            read.assert_called_once_with('SH.600519','day')

    def test_classified_vwap_passes_explicit_thresholds_and_direction(self):
        with patch.object(main.capital_service,'vwap',return_value={'partial':True,'points':[]}) as read:
            response=self.client.get('/api/classified-vwap?symbol=US.AAPL&small=100&medium=200&large=300&direction=buy')
            self.assertEqual(response.status_code,200)
            read.assert_called_once_with('US.AAPL',100,200,300,'buy')

    def test_invalid_thresholds_and_symbols_rejected_before_sdk_access(self):
        for query in ['symbol=HK.00700','symbol=US.AAPL&small=1&medium=1&large=2',
                      'symbol=US.AAPL&small=nan&medium=2&large=3','symbol=US.AAPL&direction=bogus']:
            with patch.object(main.bridge.ticker_feed,'read_ticks',side_effect=AssertionError('unexpected SDK call')):
                self.assertEqual(self.client.get('/api/classified-vwap?'+query).status_code,400)


if __name__=='__main__': unittest.main()
