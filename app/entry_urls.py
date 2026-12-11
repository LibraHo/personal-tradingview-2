import os
from urllib.parse import urlencode, urlsplit


def https_origin(setting):
    try:
        url = urlsplit(os.getenv(setting, '').strip())
        if url.scheme == 'https' and url.hostname and not (url.username or url.password):
            port = url.port
            host = f'[{url.hostname}]' if ':' in url.hostname else url.hostname
            return 'https://' + host + (f':{port}' if port and port != 443 else '')
    except ValueError:
        pass
    return ''


def matches_browser_origin(origin, host):
    return bool(origin) and origin in (f'https://{host}', https_origin('PUBLIC_TRADING_URL'))


def event_chart_url(symbol, period, mode=None):
    query = {'symbol':symbol, 'period':period}
    if symbol.startswith('US.') and period.endswith('m') and mode in ('extended', 'all'):
        query['mode'] = mode
    path = '/chart?' + urlencode(query)
    return https_origin('PUBLIC_TRADING_URL') + path
