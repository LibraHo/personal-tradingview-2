#!/usr/bin/env python3
"""Read the three Trade Desk panels via existing scoped GET routes."""
import argparse
import json
import os
import ssl
import sys
from datetime import date, datetime
from pathlib import Path
from urllib.parse import urlencode, urlsplit
from urllib.request import Request, build_opener, HTTPSHandler, ProxyHandler, HTTPRedirectHandler
from zoneinfo import ZoneInfo


class DirectOnly(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def read(scope, route, **query):
    base = os.environ.get('NAS_MARKET_API_URL', 'http://market:8000').rstrip('/')
    parts = urlsplit(base)
    if base != 'http://market:8000' and (parts.scheme != 'https' or not parts.hostname or
                                         parts.username or parts.query or parts.fragment):
        raise ValueError('Untrusted endpoint')
    path = Path.home() / '.openclaw/credentials' / ('nas-market-' + scope + '-token')
    token = Path(os.environ.get('NAS_MARKET_' + scope.upper() + '_TOKEN_FILE', path)).read_text().strip()
    url = base + '/api/v1/' + route + '?' + urlencode(query)
    request = Request(url, headers={'Authorization': 'Bearer ' + token})
    context = ssl.create_default_context(cafile=os.environ.get('NAS_MARKET_CA_FILE') or None)
    opener = build_opener(ProxyHandler({}), DirectOnly(), HTTPSHandler(context=context))
    with opener.open(request, timeout=20) as response:
        return json.load(response)


def desk(market, day, offset):
    out = {'market': market, 'day': day, 'errors': {}}
    try:
        data = read('review', 'review/dashboard', market=market, day=day)
        entry = data['entry'] or {}
        out['strategy'] = entry.get('plan') or ''
        out['revision'] = entry.get('revision')
    except (OSError, ValueError, KeyError) as exc:
        out['errors']['strategy'] = getattr(exc, 'code', 'unavailable')
    try:
        book = read('review', 'review/ledger/book', market=market, limit=100, offset=offset)
        out['plans'] = [{k: p[k] for k in ('id', 'symbol', 'status', 'period', 'side', 'title', 'revision')
                         if k in p} for p in book['plans']]
        out['next_offset'] = book.get('next_offset') if len(book['plans']) == 100 else None
    except (OSError, ValueError, KeyError) as exc:
        out['errors']['plans'] = getattr(exc, 'code', 'unavailable')
    try:
        page = read('scan', 'events', market=market, before=0, after=0, limit=30)
        fields = ('event_id', 'symbol', 'monitor_id', 'monitor_name', 'period', 'confirmed',
                  'detected_at', 'delivery_kind', 'plan_id')
        out['recent_events'] = [{k: e[k] for k in fields if k in e} for e in page['items']]
    except (OSError, ValueError, KeyError) as exc:
        out['errors']['recent_events'] = getattr(exc, 'code', 'unavailable')
    return out


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--market', choices=['CN', 'US'], required=True)
    parser.add_argument('--day', type=date.fromisoformat)
    parser.add_argument('--offset', type=int, default=0)
    args = parser.parse_args()
    if args.offset < 0:
        parser.error('offset must be non-negative')
    zone = ZoneInfo('Asia/Shanghai' if args.market == 'CN' else 'America/New_York')
    result = desk(args.market, (args.day or datetime.now(zone).date()).isoformat(), args.offset)
    print(json.dumps(result, ensure_ascii=False))
    sys.exit(int(bool(result['errors'])))
