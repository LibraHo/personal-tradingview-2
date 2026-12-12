"""OpenD I/O and worker scheduling for the native securities directory."""
import logging
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from nasmarket_scan_native import (SymbolDirectory, directory_cycle, directory_refresh, directory_worker,
                                   directory_search, directory_sources)

from .scan_io import drive

LOG = logging.getLogger(__name__)
MAX_AGE = 86400
CHECK_INTERVAL = 300
DIRECTORIES = directory_sources()


def refresh_directory(bridge, connect_db, key):
    directory_refresh(sys.modules[__name__], bridge, connect_db, key)


async def maintain_directory(bridge, connect_db, stop, connection_factory=None, markets=('CN','US')):
    with ThreadPoolExecutor(max_workers=1, thread_name_prefix='securities-directory') as worker:
        await drive(directory_worker(sys.modules[__name__], worker, bridge, connect_db, stop, connection_factory, markets))


def search_directory(bridge, connect_db, query, limit=12, market='CN'):
    return directory_search(bridge, connect_db, query, limit, market, DIRECTORIES, time, MAX_AGE)
