"""Read-only US equities adapter using Alpaca stock data and reference endpoints."""
import json
import os
import re
import threading
from datetime import datetime
from functools import lru_cache
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener
from uuid import UUID
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (alpaca_history, alpaca_bucket, alpaca_pages, alpaca_quotes,
    alpaca_ticker, alpaca_names, alpaca_search, alpaca_watchlists, alpaca_days, alpaca_environment,
    alpaca_config, alpaca_year, alpaca_sessions, alpaca_trading_days, alpaca_directory)


ET = ZoneInfo('America/New_York')
TICKER = re.compile(r'[A-Z][A-Z0-9.]{0,11}')


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def ticker(symbol):
    return alpaca_ticker(symbol, TICKER)


def local_time(value):
    parsed = datetime.fromisoformat(value.replace('Z', '+00:00'))
    if parsed.tzinfo is None:
        raise ValueError('Alpaca 行情时间缺少时区')
    return parsed.astimezone(ET)


def bucket_time(stamp, period, mode, sessions, overnight_feed):
    return alpaca_bucket(stamp, period, mode, sessions, overnight_feed, ET)


class AlpacaData:
    adjustments = ('none', 'qfq')
    live_adjustments = ()
    bar_label = 'start'

    def __init__(self, key, secret, *, feed='iex', overnight=False, paper=True):
        self.source_id, self.data_url, self.reference_url = alpaca_config(key, secret, feed, overnight, paper)
        self.feed, self.overnight = feed, overnight
        self._headers = {'APCA-API-KEY-ID': key, 'APCA-API-SECRET-KEY': secret, 'Accept': 'application/json'}
        self._http = build_opener(NoRedirect())
        self._assets_lock = threading.Lock()
        self._assets_day = None
        self._assets = {}

    def _get(self, base, path, params=None):
        url = base + path
        if params:
            url += '?' + urlencode(params)
        try:
            with self._http.open(Request(url, headers=self._headers), timeout=20) as response:
                return json.load(response)
        except HTTPError as exc:
            status = exc.code
            exc.close()
            detail = {401:'凭证无效', 403:'请检查凭证及所选行情 feed 的订阅权限',
                      429:'已达到请求限额，请稍后刷新'}.get(status, '请求失败')
            raise ValueError(f'Alpaca {path} HTTP {status}，{detail}') from None
        except (URLError, TimeoutError, OSError) as exc:
            raise RuntimeError('Alpaca 行情服务暂不可达') from exc

    @lru_cache(maxsize=32)
    def _calendar_year(self, year, checked_on):
        return alpaca_year(self, year)

    def _sessions(self, start, end):
        return alpaca_sessions(self, start, end, datetime.now(ET).date())

    def trading_days(self, symbol):
        ticker(symbol)
        return alpaca_trading_days(self, symbol, datetime.now(ET).date())

    def trading_days_between(self, symbol, start, end):
        ticker(symbol)
        return alpaca_days(self._sessions(start, end), start, end)

    def _bars(self, code, start, end, minutes, basis, feed):
        return alpaca_pages(self, code, start, end, minutes, basis, feed, local_time)

    def fetch_bars(self, key, days, end_date, adjustment):
        symbol, period, mode = key
        return alpaca_history(self, symbol, period, mode, days, end_date, adjustment, datetime, ET, TICKER)

    def snapshots(self, symbols):
        return alpaca_quotes(self, symbols, TICKER, local_time)

    def _directory(self):
        return alpaca_directory(self, datetime.now(ET).date(), TICKER)

    def names(self, symbols):
        return alpaca_names(self._directory(), symbols)

    def search_symbols(self, query, limit, market):
        return alpaca_search(self, query, limit, market)

    def watchlists(self):
        return alpaca_watchlists(self, TICKER, UUID)


def factory():
    paper, overnight = alpaca_environment(os.getenv('ALPACA_ACCOUNT_ENV', 'paper'),
                                         os.getenv('ALPACA_OVERNIGHT', 'false'))
    return AlpacaData(os.getenv('APCA_API_KEY_ID'), os.getenv('APCA_API_SECRET_KEY'),
                      feed=os.getenv('ALPACA_DATA_FEED', 'iex').lower(), overnight=overnight, paper=paper)
