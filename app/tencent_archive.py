"""Read Tencent unadjusted daily stock bars from the fetch.py JSON archive."""
import json
import os
from functools import lru_cache
from zoneinfo import ZoneInfo

from nasmarket_scan_native import TencentFiles, TencentHistory


CN = ZoneInfo('Asia/Shanghai')


@lru_cache(maxsize=16)
def _read(path, modified_ns, size):
    # Compatibility decoder for legacy date and number spellings.
    return TencentHistory(json.loads(path.read_text(encoding='utf-8')))


class TencentArchive(TencentFiles):
    source_id = 'tencent_archive'
    adjustments = ('none',)
    live_adjustments = ()
    bar_label = 'start'


def factory():
    directory = os.getenv('TENCENT_ARCHIVE_DIR')
    if not directory:
        raise ValueError('腾讯归档需要配置 TENCENT_ARCHIVE_DIR')
    return TencentArchive(directory)
