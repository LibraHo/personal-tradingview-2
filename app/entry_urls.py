"""Environment and URL parser bindings for the Rust gateway."""
import os
from urllib.parse import urlsplit

from nasmarket_scan_native import entry_chart_url, entry_matches, entry_origin, entry_trade_url


def https_origin(setting):
    try:
        return entry_origin(urlsplit(os.getenv(setting, '').strip()))
    except ValueError:
        return ''


def matches_browser_origin(origin, host):
    return entry_matches(origin, host, https_origin('PUBLIC_TRADING_URL'))


def trading_url(hostname):
    lan = https_origin('TRADING_URL')
    return entry_trade_url(lan, https_origin('PUBLIC_TRADING_URL'), urlsplit(lan).hostname == hostname)


def event_chart_url(symbol, period, mode=None):
    return entry_chart_url(https_origin('PUBLIC_TRADING_URL'), symbol, period, mode)
