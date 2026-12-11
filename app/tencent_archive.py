"""Read Tencent unadjusted daily stock bars from the fetch.py JSON archive."""
import json
import os
import re
from datetime import datetime, timedelta
from functools import lru_cache
from pathlib import Path
from zoneinfo import ZoneInfo

from nasmarket_scan_native import TencentHistory


CN = ZoneInfo('Asia/Shanghai')
STOCK = re.compile(r'(?:SH\.(?:60[0135]|688)|SZ\.(?:00[0123]|30[01]))[0-9]{3}')


@lru_cache(maxsize=16)
def _read(path, modified_ns, size):
    # File version arguments invalidate both history and the per-symbol coverage date.
    return TencentHistory(json.loads(path.read_text(encoding='utf-8')))


class TencentArchive:
    source_id = 'tencent_archive'
    adjustments = ('none',)
    live_adjustments = ()
    bar_label = 'start'

    def __init__(self, directory):
        self.directory = Path(directory)

    def _history(self, symbol):
        if not STOCK.fullmatch(symbol):
            raise ValueError('腾讯归档仅覆盖沪深主板、科创板和创业板样本股票')
        path = self.directory / (symbol.lower().replace('.', '') + '.json')
        try:
            info = path.stat()
            return _read(path, info.st_mtime_ns, info.st_size)
        except FileNotFoundError:
            raise ValueError(f'腾讯归档中没有 {symbol} 的日线文件') from None
        except OSError:
            raise ValueError(f'腾讯归档无法读取 {symbol} 的日线文件') from None
        except (TypeError, OverflowError, IndexError, KeyError):
            raise ValueError(f'腾讯归档 {symbol} 日线格式无效') from None

    def _rows(self, symbol):
        return self._history(symbol).rows()

    def history_status(self, symbol):
        try:
            last = self._history(symbol).last_day()
        except ValueError as exc:
            return {'stale': True, 'archive_as_of': None, 'history_notice': str(exc)}
        return {'stale': True, 'archive_as_of': last,
                'history_notice': f'腾讯离线归档截至 {last}，仅提供历史日线'}

    def fetch_bars(self, key, days, end_date, adjustment):
        symbol, period, mode = key
        if adjustment != 'none':
            raise ValueError('腾讯归档仅提供不复权日线')
        if (period, mode) != ('1d', 'regular'):
            raise ValueError('腾讯归档仅提供常规时段日线')
        end = end_date or datetime.now(CN).date()
        start = end - timedelta(days=days)
        return self._history(symbol).bars(symbol, start, end, CN)


def factory():
    directory = os.getenv('TENCENT_ARCHIVE_DIR')
    if not directory:
        raise ValueError('腾讯归档需要配置 TENCENT_ARCHIVE_DIR')
    return TencentArchive(directory)
