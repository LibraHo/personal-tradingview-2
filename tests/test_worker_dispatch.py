import unittest
from datetime import date
from types import SimpleNamespace
from unittest.mock import AsyncMock

from fastapi import HTTPException
from pydantic import TypeAdapter
from nasmarket_scan_native import broker_read_dispatch, broker_write_dispatch, market_dispatch


class WorkerDispatchTests(unittest.IsolatedAsyncioTestCase):
    async def test_monitor_calendar_accepts_json_pairs(self):
        from app.scan_io import drive
        from nasmarket_scan_native import scanner_dispatch

        service = SimpleNamespace(feed_identity=lambda: 'test', session_calendars={
            ('US','test','2025-01-02'): (120, {'2025-01-02':'WHOLE'}, None),
            ('US','test','2025-01-03'): (100, {'2025-01-03':'WHOLE'}, None),
        })
        # JSON decodes the nested day keys as lists, including on the socket path.
        keys = [['US','2025-01-02'],['US','2025-01-03'],['CN','2025-01-02']]
        request = scanner_dispatch(service,None,None,None,None,None,
                                   'monitor_calendar',(keys,100.))
        self.assertEqual(await drive(request), ['WHOLE',None,None])

    async def test_broker_channels(self):
        calls = []

        async def rpc(*args):
            calls.append(args)

        strategies = SimpleNamespace(disarm_all=lambda: calls.append(('disarmed',)))
        prices = TypeAdapter(float)
        for fn, channel, method, args in (
            (broker_read_dispatch, ({}, prices), 'commit', [1, 2, 3]),
            (broker_write_dispatch, (strategies, {}), 'accounts', []),
            (broker_write_dispatch, (strategies, {}), 'unlock', ['bad']),
        ):
            with self.assertRaises(HTTPException) as error:
                await fn(rpc, *channel, method, args)
            self.assertEqual(error.exception.status_code, 422)
        self.assertFalse(calls)
        await broker_write_dispatch(rpc, strategies, {}, 'lock', [])
        await broker_write_dispatch(rpc, strategies, {}, 'reconcile', [42])
        fields = [1, 'SIMULATE', 'US.X', 'BUY', 'NORMAL', '2.5']
        await broker_read_dispatch(rpc, {}, prices, 'option_size', fields)
        self.assertEqual(calls, [('disarmed',), ('lock',), ('reconcile', '42'),
                                 ('option_size', *fields[:-1], 2.5)])
        self.assertEqual(fields[-1], '2.5')

    async def test_market_handlers(self):
        state = SimpleNamespace(time_grid=AsyncMock(), scanner_dispatch=AsyncMock())
        host = SimpleNamespace(status=lambda: 'ok', app=SimpleNamespace(state=state))
        self.assertEqual(await market_dispatch(host, 'status', []), 'ok')
        await market_dispatch(host, 'time_grid', ['US.X', '1m', 'all', '2025-09-05', 5])
        state.time_grid.assert_awaited_once_with('US.X', '1m', 'all', date(2025, 9, 5), 5)
        await market_dispatch(host, 'monitors', ['a'])
        state.scanner_dispatch.assert_awaited_once_with('monitors', ['a'])

    async def test_login_channel_uses_the_registered_gate_and_never_calls_broker_rpc(self):
        from app.opend_login_api import register_opend_login
        import asyncio
        from fastapi import FastAPI
        from unittest.mock import patch

        app = FastAPI()
        register_opend_login(app, '/unused', asyncio.Lock())
        rpc = AsyncMock()
        reads, writes = app.state.opend_reads, app.state.opend_writes
        request = '{"action":"request_captcha","revision":"1234567890123456"}'
        with patch('app.opend_login_api.exchange', side_effect=lambda body: body) as exchange:
            for method, action in [('opend_status', 'status'), ('opend_captcha', 'captcha_image')]:
                result = await broker_read_dispatch(rpc, reads, None, method, [])
                self.assertEqual(result, {'action': action})
            result = await broker_write_dispatch(rpc, None, writes, 'opend_input', [request])
            self.assertEqual(result, {'action': 'request_captcha', 'revision': '1234567890123456', 'value': ''})
            for channels, body, code in [(writes, '{"value":"private"}', 422), (writes, 'x'*4097, 413),
                                         ({}, request, 422)]:
                with self.assertRaises(HTTPException) as caught:
                    await broker_write_dispatch(rpc, None, channels, 'opend_input', [body])
                self.assertEqual(caught.exception.status_code, code)
                self.assertNotIn('private', caught.exception.detail)
            self.assertEqual(exchange.call_count, 3)
        rpc.assert_not_called()

    async def test_name_batches_use_the_routed_provider(self):
        from app import main
        from unittest.mock import Mock, patch
        provider = SimpleNamespace(names=Mock(return_value={'US.SPY': 'fixture'}))
        routes = SimpleNamespace(batches=Mock(return_value=[(SimpleNamespace(provider=provider), ['US.SPY'])]))
        with patch.object(main, 'market_data', routes):
            reply = await market_dispatch(main, 'symbol_names', ['us.spy,US.SPY', False])
        self.assertEqual(reply, {'names': {'US.SPY': 'fixture'}})
        routes.batches.assert_called_once_with(['US.SPY'], 'names')
        provider.names.assert_called_once_with(['US.SPY'])
