"""Read-only US equities adapter using Alpaca stock data and reference endpoints."""
import json
import os
import re
import threading
from datetime import datetime, timedelta
from functools import lru_cache
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener
from uuid import UUID
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (alpaca_history, alpaca_bucket, alpaca_pages, alpaca_quotes,
    alpaca_ticker, alpaca_assets, alpaca_names, alpaca_search, alpaca_watchlists, alpaca_calendar, alpaca_days)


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
        if not key or not secret:
            raise ValueError('Alpaca 行情需要配置 APCA_API_KEY_ID 和 APCA_API_SECRET_KEY')
        if feed not in {'iex', 'sip'}:
            raise ValueError('ALPACA_DATA_FEED 须为 iex 或 sip')
        self.source_id = 'alpaca_' + feed + ('_boats' if overnight else '')
        self.feed, self.overnight = feed, overnight
        self.data_url = 'https://data.alpaca.markets'
        self.reference_url = 'https://paper-api.alpaca.markets' if paper else 'https://api.alpaca.markets'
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
        rows = self._get(self.reference_url, '/v2/calendar', {
            'start': f'{year}-01-01', 'end': f'{year}-12-31'})
        return alpaca_calendar(rows, year)

    def _sessions(self, start, end):
        today = datetime.now(ET).date()
        sessions = {}
        for year in range(start.year, end.year + 1):
            sessions.update(self._calendar_year(year, today))
        return sessions

    def trading_days(self, symbol):
        ticker(symbol)
        today = datetime.now(ET).date()
        return self.trading_days_between(symbol, today - timedelta(days=100), today + timedelta(days=40))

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
        today = datetime.now(ET).date()
        with self._assets_lock:
            if self._assets_day != today:
                rows = self._get(self.reference_url, '/v2/assets', {'asset_class':'us_equity', 'status':'active'})
                self._assets = alpaca_assets(rows, TICKER)
                self._assets_day = today
            return self._assets

    def names(self, symbols):
        return alpaca_names(self._directory(), symbols)

    def search_symbols(self, query, limit, market):
        return alpaca_search(self, query, limit, market)

    def watchlists(self):
        return alpaca_watchlists(self, TICKER, UUID)


def factory():
    paper = os.getenv('ALPACA_ACCOUNT_ENV', 'paper').lower()
    night = os.getenv('ALPACA_OVERNIGHT', 'false').lower()
    if paper not in ('paper', 'live') or night not in ('true', 'false'):
        raise ValueError('ALPACA_ACCOUNT_ENV 须为 paper/live；ALPACA_OVERNIGHT 须为 true/false')
    return AlpacaData(os.getenv('APCA_API_KEY_ID'), os.getenv('APCA_API_SECRET_KEY'),
                      feed=os.getenv('ALPACA_DATA_FEED','iex').lower(), overnight=night=='true', paper=paper=='paper')
