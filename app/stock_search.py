"""OpenD I/O and worker scheduling for the native securities directory."""
import asyncio
import logging
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from nasmarket_scan_native import (SymbolDirectory, directory_cycle, directory_replace,
                                   directory_search, directory_sources)

LOG = logging.getLogger(__name__)
MAX_AGE = 86400
CHECK_INTERVAL = 300
DIRECTORIES = directory_sources()


def refresh_directory(bridge, connect_db, key):
    from moomoo import RET_OK
    exchange, stock_type, kind = DIRECTORIES[key]
    with bridge.lock:
        bridge.rate_limit()
        status, frame = bridge.ensure().get_stock_basicinfo(market=exchange, stock_type=stock_type)
        bridge.last_activity = time.monotonic()
    if status != RET_OK:
        raise RuntimeError('证券目录请求失败')
    directory_replace(connect_db, key, exchange, kind, frame, time.time())


async def maintain_directory(bridge, connect_db, stop, connection_factory=None, markets=('CN','US')):
    with ThreadPoolExecutor(max_workers=1, thread_name_prefix='securities-directory') as worker:
        while not stop.is_set():
            try:
                await asyncio.get_running_loop().run_in_executor(
                    worker, directory_cycle, sys.modules[__name__], bridge, connect_db, stop, connection_factory, markets)
            except Exception:
                LOG.exception('Could not check securities directories')
            try:
                await asyncio.wait_for(stop.wait(), timeout=CHECK_INTERVAL)
            except asyncio.TimeoutError:
                pass


def search_directory(bridge, connect_db, query, limit=12, market='CN'):
    return directory_search(bridge, connect_db, query, limit, market, DIRECTORIES, time, MAX_AGE)
