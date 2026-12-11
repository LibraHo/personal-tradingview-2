"""Authenticated, same-origin forwarding to the separate read-only chart service."""
import asyncio
import os
import time
import urllib.error
import urllib.request

from fastapi import HTTPException, Request, WebSocket
from fastapi.responses import Response
from nasmarket_scan_native import chart_forward, chart_review_day
from .drawing_api import authenticate as authenticate_drawing
from .entry_urls import matches_browser_origin
from .trade_sessions import trading_owner


def register_chart_gateway(app, sessions, cookie):
    upstream = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
    async def forward(group, path, request):
        route = chart_forward(group, request.method, path)
        if route is None:
            raise HTTPException(404, '画线接口不存在' if group == 'drawing' else '行情接口不存在')
        prefix, max_bytes, timeout, offline, authorization, optional_header, challenge = route
        body = await request.body()
        if len(body) > max_bytes:
            raise HTTPException(413, '请求过大')
        url = upstream + prefix + path + ('?' + request.url.query if request.url.query else '')
        headers = {'Content-Type': 'application/json'}
        if authorization:
            headers['Authorization'] = request.headers.get('authorization', '')
        if value := request.headers.get(optional_header):
            headers[optional_header] = value

        def exchange():
            req = urllib.request.Request(url, data=body if request.method != 'GET' else None,
                                         method=request.method, headers=headers)
            try:
                with urllib.request.urlopen(req, timeout=timeout) as response:
                    return response.status, response.read()
            except urllib.error.HTTPError as exc:
                return exc.code, exc.read()

        try:
            status, payload = await asyncio.to_thread(exchange)
        except (OSError, urllib.error.URLError):
            raise HTTPException(503, offline)
        response_headers = {'WWW-Authenticate': 'Bearer'} if status == 401 and challenge else None
        return Response(payload, status_code=status, media_type='application/json', headers=response_headers)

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
        key = trading_owner(ws.cookies.get(cookie, ''))
        session = sessions.valid(key, time.time())
        if (ws.url.scheme != 'wss' or not matches_browser_origin(ws.headers.get('origin'), ws.headers.get('host', ''))
                or not session):
            await ws.close(code=1008)
            return
        await ws.accept()
        from websockets.legacy.client import connect
        url = upstream.replace('https://', 'wss://', 1).replace('http://', 'ws://', 1)
        url += '/api/stream?' + ws.url.query
        try:
            async with connect(url, open_timeout=10, max_size=2**20) as source:
                async def downstream():
                    async for message in source:
                        if not sessions.valid(key, time.time()):
                            return
                        await ws.send_text(message)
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
