"""Clock and database bindings for the browser-scoped report archive."""
import sys
from datetime import datetime, timezone

from nasmarket_scan_native import AnalysisArchive, ReportArchive as _native_archive

from .native_cache import database_error


def timestamp():
    return datetime.now(timezone.utc).isoformat(timespec='milliseconds')


class ReportArchive(AnalysisArchive):
    def __new__(cls, connect_db, database_path=None, market=False):
        return super().__new__(cls, sys.modules[__name__], connect_db, database_path, market)
