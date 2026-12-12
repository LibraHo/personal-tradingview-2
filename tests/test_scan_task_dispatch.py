"""Queue hand-offs using local asyncio tasks, without a scanner or provider."""
import asyncio
from types import SimpleNamespace
import unittest
from unittest.mock import AsyncMock

from app.scan_service import JobConflict, ScanService


class ScanTaskDispatch(unittest.IsolatedAsyncioTestCase):
    async def test_retry_uses_original_plan_and_checks_status_first(self):
        parent = {'status': 'partial', 'plan': {'id': 'p', 'version': 3}}
        service = SimpleNamespace(get=lambda kind, key: parent, submit=AsyncMock(return_value='child'))
        self.assertEqual(await ScanService.retry(service, 'job', 'browser'), 'child')
        service.submit.assert_awaited_once_with(
            parent['plan'], monitor=None, source='browser', force=True, parent=parent)
        parent['status'] = 'completed'
        with self.assertRaises(JobConflict):
            await ScanService.retry(service, 'job', 'browser')
        self.assertEqual(service.submit.await_count, 1)

    async def test_pause_waits_for_runner_cleanup_before_reloading(self):
        events = []
        job = {'id': 'job', 'status': 'queued'}

        async def wait_in_queue():
            try:
                await asyncio.Event().wait()
            finally:
                await asyncio.sleep(0)
                events.append(('done', asyncio.current_task().cancelling()))

        runner = asyncio.create_task(wait_in_queue())
        await asyncio.sleep(0)
        service = SimpleNamespace(
            get=lambda kind, key: job,
            put=lambda kind, value: events.append(('saved', value['status'])),
            job_view=lambda key: events.append(('view', key)) or job['status'],
            job_store_path=None, runners={'job': runner})
        self.assertEqual(await ScanService.control(service, 'job', 'pause'), 'paused')
        self.assertEqual(events, [('saved', 'paused'), ('done', 1), ('view', 'job')])

    def test_live_feed_identity_is_not_frozen_at_startup(self):
        main = SimpleNamespace()
        service = SimpleNamespace(main=main)
        self.assertEqual(ScanService.feed_identity(service), '')
        main.market_data = SimpleNamespace(provider=SimpleNamespace(source_id='fixture'), adjustment='none')
        self.assertEqual(ScanService.feed_identity(service), 'fixture/none')
        main.market_data.identity = 'routed'
        self.assertEqual(ScanService.feed_identity(service), 'routed')
