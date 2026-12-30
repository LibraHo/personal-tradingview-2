import asyncio
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch

from app import opend_connection as oc, scan_prewarm as warm


class ScanPacingTests(unittest.IsolatedAsyncioTestCase):
    async def test_queued_history_preserves_foreground_slots(self):
        clock = [100.0]
        waits = []

        async def sleep(seconds):
            waits.append(seconds)
            clock[0] += seconds

        async def fetch():
            await asyncio.to_thread(oc._reserve_quote, 3103)

        with tempfile.TemporaryDirectory() as folder, patch.object(oc, '_QUOTA_DIR', Path(folder)), \
                patch.object(oc, 'time', SimpleNamespace(monotonic=lambda: clock[0])), \
                patch.object(oc, 'asyncio', SimpleNamespace(sleep=sleep)):
            for i in range(339):
                await oc.scan_history_call(fetch)
                self.assertFalse(oc._SCAN_HISTORY.get())
                if i % 48 == 47:
                    for _ in range(6):
                        await fetch()
                    with self.assertRaises(oc.QuoteBudgetFull):
                        await fetch()
            self.assertEqual(waits, [31.05] * 7)

    async def test_bounded_backoff_and_cleanup(self):
        with patch.object(oc, 'asyncio', SimpleNamespace(sleep=AsyncMock())):
            for error, times in [('请求过于频繁', 3), ('本地行情限频目录权限异常', 1), ('无权限', 1)]:
                fetch = AsyncMock(side_effect=ValueError(error))
                with self.assertRaises(ValueError):
                    await oc.scan_history_call(fetch)
                self.assertEqual(fetch.await_count, times)
            with self.assertRaises(asyncio.CancelledError):
                await oc.scan_history_call(AsyncMock(side_effect=asyncio.CancelledError))
            self.assertFalse(oc._SCAN_HISTORY.get())

    async def test_prewarm_calendar_cache_and_deadline(self):
        now = warm.datetime(2026, 12, 31, 8, 45, tzinfo=warm.CN)
        targets = {('SH.600000', '1d', 'regular'): 55, ('SZ.000001', '120m', 'regular'): 30}
        service = SimpleNamespace(serial=asyncio.Lock(), calendar=SimpleNamespace(days=lambda _: {}))
        host = SimpleNamespace(scan_service=service, scope_for=lambda *_: 'opend/qfq/2026-12-31',
                               sync_state=lambda key: (55, 1, 1) if key[1] == '1d' else (0, 0, None),
                               scan_tail=AsyncMock(return_value={'bars': [1]}))
        with patch.object(warm, 'previous_targets', return_value=targets), patch.object(warm, '_now', return_value=now), \
                patch.object(warm, 'asyncio', SimpleNamespace(to_thread=asyncio.to_thread, sleep=AsyncMock())):
            await warm.prewarm(host, now)
            service.calendar.days = lambda _: {'2026-12-31': True}
            await warm.prewarm(host, now.replace(hour=9, minute=20))
            host.scan_tail.assert_not_awaited()
            await warm.prewarm(host, now)
            host.scan_tail.assert_awaited_once_with('SZ.000001', '120m', 'regular', 30)
