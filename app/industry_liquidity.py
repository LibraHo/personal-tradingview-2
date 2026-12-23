"""Provider and async lifecycle adapters for the Rust industry engine."""
import asyncio
import json
import logging
import sys
import threading
import time
import urllib.request
from contextlib import asynccontextmanager
from datetime import datetime
from zoneinfo import ZoneInfo

from nasmarket_scan_native import (
    IndustrySchedule, INDUSTRY_MARKETS as MARKETS, INDUSTRY_DDL as DDL,
    INDUSTRY_BAR_DDL as BAR_DDL, INDUSTRY_FLOW_DDL as FLOW_DDL,
    industry_archive_bars, industry_collect as collect,
    industry_eastmoney, industry_flow_checkpoint, industry_flow_report,
    industry_flow_rows as _flow_rows, industry_flow_today, industry_history as history,
    industry_load_flows, industry_refresh_saved as refresh_saved_flows,
    industry_report as liquidity_report, industry_save_flows, industry_snapshot as snapshot,
    industry_world_age, industry_world_quotes, flow_directory,
)

_host = sys.modules[__name__]


@asynccontextmanager
async def daily_collection(service):
    # The quote-only trial runs market maintenance, but not the production scanner.
    worker = asyncio.create_task(schedule(service), name='industry-liquidity')
    try:
        yield
    finally:
        worker.cancel()
        await asyncio.gather(worker, return_exceptions=True)


def archive_bars(connect_db):
    return industry_archive_bars(connect_db, time.time)


async def schedule(service):
    state = IndustrySchedule()
    while True:
        for market, (tz, _, _) in MARKETS.items():
            now = datetime.now(ZoneInfo(tz))
            if not state.due(market, now):
                continue
            try:
                if await asyncio.to_thread(collect, service, market, now):
                    state.finish(market, now)
            except Exception:
                state.fail(market, now)
                logging.getLogger(__name__).warning('%s 行业流动性采集失败，稍后重试', market, exc_info=True)
        if state.cache_due(time.time()):
            try:
                await asyncio.to_thread(archive_bars, service.db)
                await asyncio.to_thread(refresh_saved_flows, service)
            except Exception:
                logging.getLogger(__name__).warning('行业日线归档失败', exc_info=True)
            state.cache_finished(time.time())
        await asyncio.sleep(60)


# Eastmoney industry classification is independent of the quote provider.
# Python retains externally owned HTTP, threading and SQLite factory objects;
# the native engine owns admission, retries, pagination and archive projection.
_flow_lock = threading.Lock()
_flow_state = dict(days=[], total=0, loaded=0, busy=False, updated=0, retry=0)
_world_lock = threading.Lock()


def _eastmoney_fetch(path):
    req = urllib.request.Request('https://' + path, headers={
        'User-Agent': 'Mozilla/5.0', 'Referer': 'https://quote.eastmoney.com/'})
    with urllib.request.urlopen(req, timeout=8) as response:
        return json.load(response)['data']


def _eastmoney(path):
    return industry_eastmoney(_host, path)


def _flow_codes():
    with urllib.request.urlopen('https://data.eastmoney.com/bkzj/hy.html', timeout=8) as response:
        return flow_directory(response.read(2_000_000).decode('utf8', 'ignore'))


def world_report(radar):
    now = datetime.now(ZoneInfo('America/New_York'))
    return radar.cached('eastmoney:world:indices', industry_world_age(now),
                        lambda: industry_world_quotes(_host), lock=_world_lock)


def _save_flows(connect_db):
    return industry_save_flows(_host, connect_db)


def _checkpoint(connect_db, by_day):
    return industry_flow_checkpoint(_host, connect_db, by_day)


def _flow_today(connect_db, universe):
    return industry_flow_today(_host, connect_db, universe)


def _load_flows(connect_db):
    return industry_load_flows(_host, connect_db)


def flow_report(connect_db, refresh=False):
    return industry_flow_report(_host, connect_db, refresh)
