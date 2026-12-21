"""Exercise the public read-only option list without a broker or live data."""
import datetime
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import nasmarket_scan_native as native


class QuoteSource(native.OpenDQuoteSession):
    def __init__(self):
        self.lock = self
        self.calls = []

    def __enter__(self):
        return self

    def __exit__(self, *args):
        pass

    def ensure(self):
        return self

    def rate_limit(self):
        self.calls.append("limit")

    def get_option_expiration_date(self, symbol):
        return 0, SimpleNamespace(to_dict=lambda _: [dict(strike_time="2099-01-02")])

    def get_option_chain(self, symbol, **kwargs):
        self.calls.append((symbol, kwargs))
        code = "SH.10000001" if symbol.startswith("SH") else "US.AAPL990102C100000"
        return 0, SimpleNamespace(to_dict=lambda _: [
            dict(code=code, option_type="CALL", strike_price=100)
        ])


class PaperOptionChainTest(unittest.TestCase):
    def test_dates_and_contracts_need_no_volume_snapshot(self):
        source = QuoteSource()
        market = SimpleNamespace(datetime=datetime.datetime, ET=datetime.timezone.utc,
                                 CN_TZ=datetime.timezone(datetime.timedelta(hours=8)))
        market.market_data = SimpleNamespace(for_market=lambda *args: SimpleNamespace(
            feature=lambda name: source.option_profile))
        with patch.dict(sys.modules, {
            "app.opend_market": market,
            "app.opend_order_flow": SimpleNamespace(supported=lambda *args: False),
        }):
            for symbol, code in [("US.AAPL", "US.AAPL990102C100000"), ("SH.510050", "SH.10000001")]:
                dates = native.quote_feature(market, "option_profile", symbol, ("", True))
                self.assertEqual(dates, {"expirations": ["2099-01-02"]})
                expiry = dates["expirations"][0]
                response = native.quote_feature(market, "option_profile", symbol, (expiry, True))
                self.assertEqual(response["contracts"], [{"code": code, "side": "CALL", "strike": 100}])
                self.assertEqual(source.calls[-3:], ["limit", "limit", (symbol, dict(start=expiry, end=expiry))])


if __name__ == "__main__":
    unittest.main()
