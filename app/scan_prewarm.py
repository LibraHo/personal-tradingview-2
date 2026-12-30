"""Low-priority scan history I/O on the existing asyncio market lifecycle."""
import asyncio
import json
import logging
import re
from contextlib import asynccontextmanager, suppress
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

CN = ZoneInfo("Asia/Shanghai")
log = logging.getLogger(__name__)
# Only the already scheduled CN six-red scopes. Do not infer a new universe.
_SCOPES = {
    "OpenClaw CN 午盘日线预览刚六红": ("1d", 55),
    "OpenClaw CN 午盘120m收线刚六红": ("120m", 30),
    "OpenClaw CN 尾盘行业板块连续六红1至3根": ("1d", 55),
}


def previous_targets(host, now):
    start = now.replace(hour=0, minute=0, second=0, microsecond=0)
    since = (start - timedelta(days=14)).timestamp()
    targets = {}
    with host.connect_db() as db:
        for name, (period, days) in _SCOPES.items():
            # Short read-only snapshot. Never carry the database across an await.
            row = db.execute("""
                SELECT j.payload FROM scan_job_history h JOIN scan_jobs j ON j.id=h.id
                WHERE h.market='CN' AND h.status IN ('completed','partial')
                  AND h.created>=? AND h.created<? AND json_extract(h.payload,'$.plan_name')=?
                ORDER BY h.created DESC LIMIT 1
            """, (since, start.timestamp(), name)).fetchone()
            if not row:
                continue
            job = json.loads(row[0])
            if job.get('source') != 'api' or job['plan']['periods'] != [period]:
                continue
            for item in job.get('targets') or []:
                symbol = item.get('symbol', '')
                if re.fullmatch(r'(?:SH|SZ)\.(?:\d{6}|LIST\d{4,6})', symbol):
                    targets[(symbol, period, 'regular')] = days
    return targets


def _now():
    return datetime.now(CN)


async def prewarm(host, now):
    if now.weekday() >= 5 or not '08:45' <= now.strftime('%H:%M') < '09:20':
        return
    service = host.scan_service
    if not host.scope_for('SH.000001', '1d').startswith('opend/qfq/'):
        return
    targets = await asyncio.to_thread(previous_targets, host, now)
    if not targets or now.date().isoformat() not in await asyncio.to_thread(service.calendar.days, 'SH.000001'):
        return
    deadline = now.replace(hour=9, minute=20, second=0, microsecond=0)
    warmed = failed = cached = 0
    for key, days in targets.items():
        if _now() >= deadline:
            break
        try:
            known, success, latest = await asyncio.to_thread(host.sync_state, key)
            if known >= days and success and latest:
                cached += 1
                continue
            while service.serial.locked() and _now() < deadline:
                await asyncio.sleep(3)
            if _now() >= deadline:
                break
            data = await host.scan_tail(*key, days)
            if data['bars']:
                warmed += 1
            else:
                failed += 1
        except Exception:
            failed += 1
        if failed >= 5 and failed > warmed:
            break
        await asyncio.sleep(3)
    log.info("CN scan prewarm targets=%d warmed=%d cached=%d failed=%d", len(targets), warmed, cached, failed)


async def worker(host):
    while True:
        now = _now()
        start = now.replace(hour=8, minute=45, second=0, microsecond=0)
        if now < start:
            await asyncio.sleep((start - now).total_seconds())
            continue
        try:
            await prewarm(host, now)
        except Exception:
            log.exception("CN scan prewarm unavailable")
        await asyncio.sleep(max(1, (start + timedelta(days=1) - _now()).total_seconds()))


@asynccontextmanager
async def scheduled_history(host):
    task = asyncio.create_task(worker(host), name='cn-scan-prewarm')
    try:
        yield
    finally:
        task.cancel()
        with suppress(asyncio.CancelledError):
            await task
