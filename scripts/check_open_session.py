"""Single bounded quote check, only inside the isolated review container.

Run during regular trading. No scheduler, no extra history requests, no broker.
Weekends and breaks exit before opening a connection. On a holiday, a halted
symbol or an idle feed, lack of real observations never counts as success.
"""
from datetime import datetime
import json
import math
import os
import time
from urllib.parse import urlencode
from urllib.request import urlopen
from zoneinfo import ZoneInfo

from websockets.sync.client import connect


MARKETS = {
    'CN': ('SH.600000', 'Asia/Shanghai', [(570, 690), (780, 900)]),
    'US': ('US.AAPL', 'America/New_York', [(570, 960)]),
}


def in_window(now, sessions):
    minute = now.hour * 60 + now.minute
    return now.weekday() < 5 and any(start <= minute < stop - 2 for start, stop in sessions)


def sample(message, now):
    if message.get('type') in ('heartbeat', 'status'):
        if message.get('connected') is not True:
            raise RuntimeError('Quote stream disconnected')
        return None
    if message.get('type') != 'bar' or not message.get('series_revision'):
        raise RuntimeError('Missing bar or series revision')
    bar = message['bar']
    values = tuple(bar[k] for k in ('time', 'open', 'high', 'low', 'close', 'volume'))
    if not all(isinstance(x, (int, float)) and math.isfinite(x) for x in values):
        raise RuntimeError('Non-numeric quote update')
    stamp, opening, high, low, close, volume = values
    if stamp < now - 330 or stamp > now + 305:
        return None  # Initial catch-up may replay older bars.
    if not (0 < low <= min(opening, close) <= max(opening, close) <= high and volume >= 0):
        raise RuntimeError('Invalid OHLCV')
    return values


def changed(previous, current):
    if previous is None:
        return True
    return current[0] > previous[0] or (current[0] == previous[0] and current[-1] > previous[-1])


def check(market, symbol, day):
    params = urlencode(dict(symbol=symbol, period='5m', mode='regular'))
    uri = 'ws://127.0.0.1:8000/api/stream?' + params
    previous = None
    for needed in (2, 1):
        deadline = time.monotonic() + 50
        with connect(uri, open_timeout=8, close_timeout=3, proxy=None) as ws:
            while needed:
                left = deadline - time.monotonic()
                if left <= 0:
                    raise TimeoutError
                item = sample(json.loads(ws.recv(timeout=left)), time.time())
                if item is not None and changed(previous, item):
                    previous = item
                    needed -= 1
        time.sleep(1)
    print(market, 'bar progression and fresh increment after client reconnect OK', flush=True)
    url = 'http://127.0.0.1:8000/api/classified-vwap?' + urlencode({'symbol': symbol})
    with urlopen(url, timeout=30) as response:
        report = json.load(response)
    if report.get('trade_date') != day or not report.get('points') or not report.get('sample_count'):
        raise RuntimeError('Missing same-day classified VWAP samples')
    print(market, 'same-day VWAP points', len(report['points']), 'samples', report['sample_count'])


def main():
    if (os.getenv('NAS_MARKET_QUOTE_TRIAL') != '1' or os.getenv('BROKER_PROVIDER') != 'disabled'
            or os.getenv('OPEND_HOST') != 'review-quote-link'):
        raise SystemExit('Only the isolated quote review container is supported')
    tested = False
    for market, (symbol, zone, sessions) in MARKETS.items():
        now = datetime.now(ZoneInfo(zone))
        if not in_window(now, sessions):
            print(market, 'outside regular test window, skipped')
            continue
        tested = True
        try:
            check(market, symbol, now.date().isoformat())
        except Exception as exc:
            raise SystemExit(f'{market} unverified: {type(exc).__name__}') from None
    if not tested:
        raise SystemExit(77)


if __name__ == '__main__':
    main()
