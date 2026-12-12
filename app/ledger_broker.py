"""Read-only, source-isolated account archives for the US ledger."""
import asyncio
import logging
import sqlite3
import threading
from contextlib import contextmanager
from datetime import date, datetime, timedelta, timezone
from functools import lru_cache
from typing import Literal
from zoneinfo import ZoneInfo
from fastapi import HTTPException

from nasmarket_scan_native import archive_schema as schema, archive_request, archive_once

from .broker_provider import ArchiveError, BrokerRejected, broker_config
from .ledger import ingest_broker

ET = ZoneInfo('America/New_York')
INTERVAL = 300
REQUEST_GAP = 4
log = logging.getLogger(__name__)


class WorkerStopping(Exception):
    """Keep the durable range for replay on restart."""


def _utcnow():
    return datetime.now(timezone.utc)


class Sync:
    def __init__(self, connect_db, broker_factory=None, ingest=None, *, config=None, database_path=None):
        self.connect_db = connect_db
        self.database_path = database_path
        self.config = config or broker_config()
        self.provider = self.config.source_id
        self.broker_factory = broker_factory or self.config.factory
        self.ingest = ingest or self.ingest_records
        self.wake = asyncio.Event()

    def ingest_records(self, connect, account, stamp, positions, fills):
        return ingest_broker(connect, account, stamp, positions, fills, provider=self.provider, database_path=self.database_path)

    @property
    def enabled(self):
        return 'archive' in self.config.capabilities

    @contextmanager
    def connect(self):
        with self.connect_db() as db:
            db.execute('PRAGMA busy_timeout=30000')
            yield db

    def status(self):
        return archive_request(self)

    def queue(self, start=None, end=None):
        return archive_request(self, True, start, end)

    def once(self, stopping=None):
        archive_once(self, stopping)


@lru_cache(maxsize=16)
def _service(connect_db, config):
    return Sync(connect_db, config=config)


def service(connect_db):
    return _service(connect_db, broker_config())


async def run(connect_db, database_path=None):
    worker = service(connect_db)
    worker.database_path = database_path
    if not worker.enabled:
        return
    worker.wake = asyncio.Event()
    stopping = threading.Event()
    while True:
        worker.wake.clear()
        pending = asyncio.create_task(asyncio.to_thread(worker.once, stopping))
        try:
            await asyncio.shield(pending)
        except asyncio.CancelledError:
            stopping.set()
            await pending
            raise
        except (OSError, sqlite3.Error) as exc:
            log.warning('Broker ledger worker storage unavailable (%s)', type(exc).__name__)
        # Avoid repeatedly hitting the broker when the client requests several refreshes.
        await asyncio.sleep(REQUEST_GAP)
        try:
            await asyncio.wait_for(worker.wake.wait(), INTERVAL - REQUEST_GAP)
        except asyncio.TimeoutError:
            pass


def install(app, agent, connect_db):
    worker = service(connect_db)
    app.state.archive_provider = dict(source=worker.provider, enabled=worker.enabled, interval_seconds=INTERVAL)

    async def wake():
        worker.wake.set()

    app.state.archive_wake = wake

    @agent.get('/ledger/opend', include_in_schema=False)
    @agent.get('/ledger/broker', summary='读取美股持仓和成交自动同步状态')
    @app.get('/api/review/ledger/opend', include_in_schema=False)
    @app.get('/api/review/ledger/broker')
    def sync_status(market: Literal['US'] = 'US'):
        return worker.status()

    @agent.post('/ledger/opend/sync', include_in_schema=False)
    @agent.post('/ledger/broker/sync', summary='刷新美股持仓和成交，可按美东日期补拉历史')
    @app.post('/api/review/ledger/opend/sync', include_in_schema=False)
    @app.post('/api/review/ledger/broker/sync')
    async def sync_now(market: Literal['US'] = 'US', start: date | None = None, end: date | None = None):
        result = await asyncio.to_thread(worker.queue, start, end)
        if result['state'] == 'queued':
            worker.wake.set()
        return result
