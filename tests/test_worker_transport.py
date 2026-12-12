"""Private socket contract with in-memory providers and no external connectivity."""
import asyncio
import json
import tempfile
import unittest
from datetime import date
from pathlib import Path
from types import SimpleNamespace

from fastapi import HTTPException
from fastapi.encoders import jsonable_encoder
from starlette.responses import JSONResponse

from app.transport import quote_stream_socket, worker_socket


class WorkerTransportTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / 'worker.sock'

    async def request(self, fields):
        reader, writer = await asyncio.open_unix_connection(self.path)
        try:
            payload = json.dumps(fields).encode()
            writer.write(len(payload).to_bytes(4, 'big') + payload)
            await writer.drain()
            return await asyncio.wait_for(reader.read(), 3)
        finally:
            writer.close()
            await writer.wait_closed()

    async def test_worker_json_and_status(self):
        calls = []

        async def dispatch(name, args):
            calls.append(name)
            if name == 'error':
                raise HTTPException(409, '版本冲突')
            if name == 'date':
                return {'day': date(2026, 3, 9)}
            if name == 'accepted':
                return JSONResponse({'id': 42}, status_code=202)
            return args[0]

        async with await worker_socket(self.path, dispatch):
            data = {'bars': [None, True, 2**80, 1e-5, 1e18, -0.0, '行情\n"'], '_sa_ignore': 1}
            body = JSONResponse(jsonable_encoder(data)).body
            self.assertEqual(await self.request(['bars', [data]]), b'\x00\xc8' + body)
            self.assertEqual(await self.request(['date', []]), b'\x00\xc8{"day":"2026-03-09"}')
            self.assertEqual(await self.request(['accepted', []]), b'\x00\xca{"id":42}')
            self.assertEqual(await self.request(['error', []]),
                             (409).to_bytes(2, 'big') + JSONResponse({'detail': '版本冲突'}).body)
        self.assertEqual(calls, ['bars', 'date', 'accepted', 'error'])

    async def test_quote_subscription_and_frames(self):
        observed = []
        message = {'type': 'error', 'message': '行情\n中断', 'price': 0.00001}

        async def run_chart_stream(pipe, header):
            observed.append((pipe.query_params, header))
            await pipe.accept()
            await pipe.send_json(message)
            await pipe.close(code=1008)

        main = SimpleNamespace(run_chart_stream=run_chart_stream)
        async with await quote_stream_socket(self.path, main):
            result = await self.request(['US.SPY', '5m', 'all'])
        self.assertEqual(observed, [({'symbol': 'US.SPY', 'period': '5m', 'mode': 'all'}, '')])
        self.assertEqual(result, b'A\nM' + JSONResponse(message).body + b'\nC1008\n')
