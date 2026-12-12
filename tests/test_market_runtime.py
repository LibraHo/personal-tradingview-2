"""Offline lifecycle checks with no provider, directory or broker network I/O."""
import asyncio
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from app import main, market_analysis


class MarketRuntimeTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.events = []
        self.provider = SimpleNamespace(close=lambda: self.events.append('provider'))
        self.router = SimpleNamespace(
            configured_providers=lambda: [self.provider],
            for_market=lambda market, _: SimpleNamespace(provider=self.provider),
        )

        async def maintenance():
            try:
                await asyncio.Event().wait()
            finally:
                self.events.append('maintenance')

        async def start():
            await asyncio.sleep(0)
            self.events.append('start')

        async def stop():
            self.events.append('stop')

        self.scan = SimpleNamespace(start=start, stop=stop, calendar=None)
        self.enterContext(patch.multiple(main, init_db=lambda: None, market_data=self.router,
            scan_service=self.scan, maintenance=maintenance, loop=None,
            streams=SimpleNamespace(close=lambda: self.events.append('streams'))))
        self.enterContext(patch.object(main.drawing_api, 'drawing_token', return_value='test'))
        self.enterContext(patch.object(market_analysis, 'local_bar_reader', None))

    async def test_partial_start_releases_scanner_tasks_streams_and_providers(self):
        async def fail():
            await asyncio.sleep(0)
            raise RuntimeError('startup failed')

        self.scan.start = fail
        with self.assertRaisesRegex(RuntimeError, 'startup failed'):
            async with main.lifespan(main.app):
                self.fail('should not accept requests')
        self.assertEqual(self.events, ['stop', 'maintenance', 'streams', 'provider'])
        self.assertIsNone(main.loop)
        self.assertIsNone(market_analysis.local_bar_reader)

    async def test_read_on_owner_loop_and_drain_directory_before_provider(self):
        async def waiting(*args):
            await asyncio.Event().wait()

        async def directory(bridge, connect, stop, factory, markets):
            self.assertEqual(markets, {'US'})
            await stop.wait()
            self.events.append('directory')

        async def older(symbol, before):
            self.assertIs(asyncio.get_running_loop(), main.loop)
            return symbol, before

        self.router.for_market = lambda market, _: SimpleNamespace(
            provider=main.bridge if market == 'US' else self.provider)
        with (patch.object(main, 'maintain_directory', directory),
              patch.object(main, 'older_bars', older),
              patch('app.notifications.Notifications.run', waiting),
              patch('app.ledger_broker.run', waiting), patch('app.plan_daily.run', waiting)):
            async with main.lifespan(main.app):
                data = await asyncio.to_thread(market_analysis.local_bar_reader, {'symbol': 'US.TEST', 'before': 42})
                self.assertEqual(data, ('US.TEST', 42))
        self.assertEqual(self.events, ['start', 'directory', 'stop', 'maintenance', 'streams', 'provider'])
        self.assertIsNone(main.loop)
        self.assertIsNone(market_analysis.local_bar_reader)


class ArchiveScheduleTests(unittest.IsolatedAsyncioTestCase):
    async def test_refresh_is_coalesced_and_shutdown_drains_pending_work(self):
        from app import ledger_broker
        loop = asyncio.get_running_loop()
        second = asyncio.Event()
        events = []

        def once(stopping):
            if not events:
                events.append('first')
                loop.call_soon_threadsafe(worker.wake.set)
                loop.call_soon_threadsafe(worker.wake.set)
                return
            events.append('second')
            loop.call_soon_threadsafe(second.set)
            if stopping.wait(2):
                events.append('stopped')

        worker = SimpleNamespace(enabled=True, once=once)
        with patch.object(ledger_broker, 'service', return_value=worker), patch.object(ledger_broker, 'REQUEST_GAP', 0):
            task = asyncio.create_task(ledger_broker.run(None, 'test-path'))
            try:
                await asyncio.wait_for(second.wait(), 2)
            finally:
                task.cancel()
                with self.assertRaises(asyncio.CancelledError):
                    await task
        self.assertEqual(events, ['first', 'second', 'stopped'])
        self.assertEqual(worker.database_path, 'test-path')

    async def test_disabled_archive_stays_offline(self):
        from app import ledger_broker
        worker = SimpleNamespace(enabled=False)
        with patch.object(ledger_broker, 'service', return_value=worker):
            await ledger_broker.run(None)
        self.assertFalse(hasattr(worker, 'wake'))
