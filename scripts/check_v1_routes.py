"""Regenerate the route table from a checkout or check it against the V1 contract."""
import argparse
from difflib import unified_diff
import os
from pathlib import Path
import sys
import tempfile


def inventory():
    from fastapi.routing import APIRoute, APIWebSocketRoute
    from app.main import app as market
    from app.trade_api import app as trading

    lines = ["# V1 接口对照", "", "基线包含 OpenD 交易配置。每行对应一个服务、协议方法、路径和处理函数。"
             "同一路径在不同服务有独立的鉴权和验收要求。", "",
             "| 服务 | 方法 | 路径 | 兼容实现 |", "|---|---|---|---|"]
    for service, app in [('看盘', market), ('交易 TLS', trading)]:
        for route in app.routes:
            if isinstance(route, APIRoute):
                methods = sorted(route.methods)
            elif isinstance(route, APIWebSocketRoute):
                methods = ['WS']
            else:
                continue
            handler = route.endpoint
            for method in methods:
                lines.append(f"| {service} | {method} | `{route.path}` | `{handler.__module__}.{handler.__name__}` |")
    return '\n'.join(lines) + '\n'


def main():
    root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, default=root)
    parser.add_argument('--record', action='store_true')
    args = parser.parse_args()
    sys.path.insert(0, str(args.source.resolve()))
    with tempfile.TemporaryDirectory() as tmp:
        os.environ.update(DB_PATH=f'{tmp}/market.sqlite3', TRADING_DATA_DIR=f'{tmp}/trade',
                          MARKET_DATA_PROVIDER='opend', BROKER_PROVIDER='opend', MARKET_DATA_ROUTES='{}')
        actual = inventory()
    baseline = root / 'docs/ROUTES.md'
    if args.record:
        baseline.write_text(actual, encoding='utf8')
    else:
        expected = baseline.read_text(encoding='utf8')
        if actual != expected:
            sys.exit(''.join(unified_diff(expected.splitlines(True), actual.splitlines(True),
                                          fromfile='V1', tofile='V2')))
        print(f'{len(actual.splitlines()) - 6} service/method/path entries match V1')


if __name__ == '__main__':
    main()
