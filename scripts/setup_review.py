"""Interactive one-time local setup for the isolated trial platform only."""
import getpass
import http.client
import json
import os
from pathlib import Path
import ssl
import sys


def main():
    if (os.environ.get('BROKER_PROVIDER') != 'disabled'
            or os.environ.get('NAS_MARKET_QUOTE_TRIAL') != '1'
            or os.environ.get('OPEND_HOST') != 'review-quote-link'
            or not sys.stdin.isatty()):
        raise SystemExit('仅限独立验收容器的交互终端')
    root = Path('/trade-data')
    if (root / 'auth.json').exists():
        print('验收平台已初始化，未更改密码。')
        return
    password = getpass.getpass('设置独立的验收平台密码（12 到 256 位，请勿使用券商密码） ')
    if not 12 <= len(password) <= 256 or password != getpass.getpass('再次输入验收平台密码 '):
        raise SystemExit('密码长度不符或两次输入不一致。')
    code = (root / 'setup-code.txt').read_text().strip()
    tls = ssl.create_default_context(cafile='/tls/cert.pem')
    conn = http.client.HTTPSConnection('127.0.0.1', 8443, context=tls, timeout=12)
    try:
        conn.request('POST', '/api/trade/setup', json.dumps(dict(password=password, setup_code=code)),
                     {'Origin': 'https://127.0.0.1:8443', 'Content-Type': 'application/json'})
        if conn.getresponse().status != 200:
            raise SystemExit('验收平台拒绝初始化，请检查密码规则。')
    finally:
        conn.close()
    print('验收平台已初始化。未连接券商账户。')


if __name__ == '__main__':
    main()
