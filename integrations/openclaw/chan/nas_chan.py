#!/usr/bin/env python3
"""Read confirmed market bars and Chan evidence. No write or order methods."""
import argparse
import json
import os
from pathlib import Path
import ssl
import sys
from urllib.error import HTTPError
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, HTTPSHandler, ProxyHandler, Request, build_opener

INTERNAL = 'http://market:8000'


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def fetch(query):
    base = os.getenv('NAS_MARKET_API_URL', INTERNAL).rstrip('/')
    target = urlsplit(base)
    if base != INTERNAL and (target.scheme != 'https' or not target.hostname
                             or target.username is not None or target.fragment or target.query):
        raise ValueError('需要内部行情服务地址或已受信任的 HTTPS 服务')
    handlers = [NoRedirect(), ProxyHandler({})]
    if target.scheme == 'https':
        handlers.append(HTTPSHandler(context=ssl.create_default_context(
            cafile=os.getenv('NAS_MARKET_CA_FILE') or None)))
    token = Path(os.getenv('NAS_MARKET_SCAN_TOKEN_FILE',
                 Path.home() / '.openclaw/credentials/nas-market-scan-token')).read_text().strip()
    if not token:
        raise ValueError('未配置只读凭证')
    req = Request(base + '/api/v1/chan?' + urlencode(query),
                  headers={'Authorization': 'Bearer ' + token})
    with build_opener(*handlers).open(req, timeout=40) as response:
        result = json.load(response)
    if (result['source']['symbol'] != query['symbol']
            or result['source']['period'] != query['period']
            or result['structure']['chan_policy'] != 'strict'
            or result['structure']['six'] != (query.get('six') == 'true')
            or (query.get('adjustment') and result['source']['adjustment'] != query['adjustment'])):
        raise ValueError('行情口径与请求不一致')
    return result


def summary(report, all_legs=False):
    s, audit = report['structure'], report['audit']
    points = s['strokes']
    centers = []
    for item in audit['chart_centers']:
        i = item['platform']
        z = s['platforms'][i]
        check = item['matched_center']
        center = dict(z, position=item['close_position'], matched_center=check,
                      known_bar=audit['centers'][check]['known_bar'] if check is not None else None)
        if all_legs or i == len(s['platforms']) - 1:
            center['legs'] = [dict(leg, start=points[leg['from_index']], end=points[leg['to_index']])
                              for leg in item['legs']]
        centers.append(center)
    return dict(source=report['source'], lookback=report['lookback'], as_of=s['as_of'],
                stale=s['stale'], close=s['close'], trend=s.get('trend'), centers=centers,
                analysis=s.get('analysis'), audit_profile=audit['profile'], tail_unconfirmed=s.get('tail', []),
                candidates=[] if s['stale'] else s['candidates'],
                divergence={} if s['stale'] else s['divergence'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('symbol')
    parser.add_argument('--period', default='1m')
    parser.add_argument('--mode', choices=('regular', 'extended', 'all'), default='regular')
    parser.add_argument('--six', action='store_true')
    parser.add_argument('--unadjusted', action='store_true')
    parser.add_argument('--context', action='store_true', help='核对最近锁定笔区间内的下级周期')
    parser.add_argument('--all-legs', action='store_true')
    parser.add_argument('--full', action='store_true')
    args = parser.parse_args()
    query = dict(symbol=args.symbol.upper(), period=args.period, mode=args.mode)
    if args.context:
        query['context'] = 'true'
    if args.six:
        query['six'] = 'true'
    if args.unadjusted:
        query['adjustment'] = 'none'
    try:
        report = fetch(query)
        value = report if args.full else summary(report, args.all_legs)
        print(json.dumps(value, ensure_ascii=False, allow_nan=False))
    except HTTPError as exc:
        sys.exit(f'NAS Market HTTP {exc.code}，请检查只读权限、周期及行情覆盖。')
    except (OSError, ValueError, KeyError, IndexError, TypeError) as exc:
        sys.exit(f'NAS Market 无法提供可靠的结构数据（{type(exc).__name__}）。')


if __name__ == '__main__':
    main()
