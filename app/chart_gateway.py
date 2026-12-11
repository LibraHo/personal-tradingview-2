"""Authenticated, same-origin forwarding to the separate read-only chart service."""
import asyncio
import os
import time

from fastapi import HTTPException, Request, WebSocket
from nasmarket_scan_native import ChartForward, GatewayStream, chart_review_day
from .drawing_api import authenticate as authenticate_drawing
from .entry_urls import matches_browser_origin


def register_chart_gateway(app, sessions, cookie):
    upstream = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
    async def forward(group, path, request):
        route = ChartForward(group, request.method, path)
        upstream_request = route.request(upstream, request, await request.body())
        return await asyncio.to_thread(route.exchange, upstream_request)

    @app.get('/api/drawings/{path:path}')
    @app.post('/api/drawings/{path:path}')
    @app.patch('/api/drawings/{path:path}')
    @app.delete('/api/drawings/{path:path}')
    @app.put('/api/drawings/{path:path}')
    async def drawing_proxy(path: str, request: Request):
        authenticate_drawing(request)
        return await forward('drawing', path, request)

    @app.patch('/api/v1/review/days/{day}')
    async def review_patch_proxy(day: str, request: Request):
        if not chart_review_day(day):
            raise HTTPException(404, '复盘接口不存在')
        return await agent_proxy('review/days/' + day, request)

    @app.get('/api/v1/{path:path}')
    @app.post('/api/v1/{path:path}')
    @app.put('/api/v1/{path:path}')
    @app.delete('/api/v1/{path:path}')
    async def agent_proxy(path: str, request: Request):
        return await forward('agent', path, request)

    @app.get('/api/market/{path:path}')
    @app.post('/api/market/{path:path}')
    @app.put('/api/market/{path:path}')
    @app.delete('/api/market/{path:path}')
    async def market_proxy(path: str, request: Request):
        return await forward('market', path, request)

    @app.websocket('/api/market/stream')
    async def market_stream(ws: WebSocket):
        stream = GatewayStream(ws, cookie, sessions, time.time)
        if not stream.admits(ws, matches_browser_origin):
            await ws.close(code=1008)
            return
        await ws.accept()
        try:
            async with stream.connect(upstream, ws) as source:
                async def downstream():
                    async for message in source:
                        send = stream.forward(ws, message)
                        if send is None:
                            return
                        await send
                async def disconnected():
                    while True:
                        if (await ws.receive())['type'] == 'websocket.disconnect':
                            return
                tasks = [asyncio.create_task(downstream()), asyncio.create_task(disconnected())]
                try:
                    await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
                finally:
                    for task in tasks:
                        task.cancel()
                    await asyncio.gather(*tasks, return_exceptions=True)
        except Exception:
            pass
        finally:
            try:
                await ws.close(code=1001)
            except RuntimeError:
                pass
