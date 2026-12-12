"""Strategy registry with a legacy-compatible SQLite connection factory."""
from contextlib import closing, contextmanager
from functools import partial
import json
import sqlite3
import sys
import time
import uuid

from nasmarket_scan_native import StrategyDatabase, StrategyRegistry
from .native_cache import database_error
from .strategy_rules import validate_strategy


@contextmanager
def _connect(path):
    with closing(sqlite3.connect(path, timeout=5)) as db, db:
        db.row_factory = sqlite3.Row
        yield db


class StrategyStore(StrategyRegistry):
    def __new__(cls, path):
        path = str(path)
        return super().__new__(cls, path, StrategyDatabase(path, database_error),
                               partial(_connect, path), sys.modules[__name__])
