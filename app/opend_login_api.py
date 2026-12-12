"""TLS gateway to the narrowly scoped, private OpenD login adapter."""
import asyncio
import os
from pathlib import Path

from fastapi import HTTPException, Request
from nasmarket_scan_native import (
    opend_login_input, opend_login_request, opend_restart_allowed,
    opend_restart_begin, opend_restart_safe, opend_restart_observed,
)


class BridgeRejected(HTTPException):
    def __init__(self, message, not_started=False):
        super().__init__(409, message)
        self.not_started = not_started


def exchange(body):
    return opend_login_request(os.getenv('OPEND_LOGIN_SOCKET', ''), body, HTTPException, BridgeRejected)


def ensure_restart_safe(app, root):
    opend_restart_safe(app.state, Path(root), HTTPException)


def register_opend_login(app, root, trade_gate):
    guard = asyncio.Lock()
    app.state.opend_restarting = False
    app.state.opend_restart_generation = -1
    app.state.opend_restart_instance = ''
    app.state.opend_restart_task = None

    @app.get('/api/trade/opend/status')
    async def status():
        try:
            result = await asyncio.to_thread(exchange, {'action': 'status'})
            opend_restart_observed(app.state, result, False, HTTPException)
            return result
        except HTTPException as exc:
            return {'available': False, 'stage': 'unavailable', 'revision': '', 'version': '',
                    'message': exc.detail, 'retry_allowed': False}

    @app.get('/api/trade/opend/captcha')
    async def captcha():
        return await asyncio.to_thread(exchange, {'action': 'captcha_image'})

    @app.post('/api/trade/opend/input')
    async def submit(request: Request):
        raw = bytearray()
        try:
            async for block in request.stream():
                if len(raw) + len(block) > 4096:
                    raise HTTPException(413, '登录请求过大')
                raw.extend(block)
            action, revision, value = opend_login_input(raw, HTTPException)
        finally:
            raw.clear()
        return await apply_input(action, revision, value)

    async def apply_input(action, revision, value):
        async with guard:
            if action == 'restart':
                opend_restart_allowed(app.state, HTTPException)
                # Serialize with broker submissions and strategy operations.
                try:
                    await asyncio.wait_for(trade_gate.acquire(), timeout=.2)
                except asyncio.TimeoutError:
                    raise HTTPException(409, '券商操作仍在进行，请稍后再试')
                try:
                    previous = await asyncio.to_thread(exchange, {'action': 'status'})
                    opend_restart_begin(app.state, previous, revision, ensure_restart_safe, app, root, HTTPException)
                except BaseException:
                    trade_gate.release()
                    raise
                async def restart():
                    try:
                        result = await asyncio.to_thread(exchange, {'action': 'restart', 'revision': revision})
                        opend_restart_observed(app.state, result, True, HTTPException)
                        return result
                    except BridgeRejected as exc:
                        if exc.not_started:
                            app.state.opend_restarting = False
                        raise
                    finally:
                        trade_gate.release()
                task = asyncio.create_task(restart())
                app.state.opend_restart_task = task
                task.add_done_callback(lambda done: None if done.cancelled() else done.exception())
                # A browser closing must not release the broker gate while restart is running.
                return await asyncio.shield(task)
            return await asyncio.to_thread(exchange, {'action': action, 'revision': revision, 'value': value})

    # The private Rust command channel must use the same broker gate, restart
    # task and generation observations as a framework request.
    app.state.opend_reads = {'opend_status': status, 'opend_captcha': captcha}
    app.state.opend_writes = {'opend_input': apply_input}
