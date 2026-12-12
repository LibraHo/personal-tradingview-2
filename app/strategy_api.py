"""Small bounded monitor scheduler inside the TLS trading gateway."""
import asyncio
import os
import sys
import time
from .scan_io import drive
from fastapi import HTTPException, Request
from nasmarket_scan_native import (
    StrategyCommands, strategy_market_evaluate, strategy_monitor,
)
from .strategy_rules import validate_strategy, PERIOD_SECONDS
from .strategy_store import StrategyStore


async def market_evaluate(config,lease=False):
    base = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000')
    return await asyncio.to_thread(strategy_market_evaluate, base, config, lease)


def register_strategy_api(app,root,sessions,rpc):
    store=StrategyStore(root/'strategies.sqlite3')
    app.state.strategies=store
    commands = StrategyCommands(store, validate_strategy, HTTPException)

    @app.get('/api/trade/strategies')
    async def listing():
        return commands.list()

    @app.post('/api/trade/strategies/save')
    async def save(body:dict):
        return commands.save(body)

    @app.post('/api/trade/strategies/test')
    async def test(body:dict):
        return await drive(commands.evaluate(body, app.state, sys.modules[__name__], False))

    @app.post('/api/trade/strategies/start')
    async def start(body:dict):
        return await drive(commands.evaluate(body, app.state, sys.modules[__name__], True))

    @app.post('/api/trade/strategies/delete')
    async def delete(body:dict):
        return commands.delete(body)

    @app.get('/api/trade/strategies/events')
    async def events(id:str):
        return commands.events(id)

    @app.post('/api/trade/strategies/arm')
    async def arm(body:dict,request:Request):
        return await authorize(body, request.state.owner)

    async def authorize(body, owner):
        return await drive(commands.authorize(body, owner, rpc, time.time))

    @app.post('/api/trade/strategies/disarm')
    async def disarm(body:dict):
        return commands.disarm(body)

    # Both transports must use this exact registry. Grants are process-local.
    app.state.strategy_reads = {'strategy_list': listing, 'strategy_events': events}
    app.state.strategy_writes = {
        'strategy_save': save, 'strategy_test': test, 'strategy_start': start,
        'strategy_delete': delete, 'strategy_arm': authorize, 'strategy_disarm': disarm,
    }

    async def poll_once():
        await drive(strategy_monitor(sys.modules[__name__], store, sessions, rpc, True))

    app.state.strategy_poll_once = poll_once

    async def poll():
        await drive(strategy_monitor(sys.modules[__name__], store, sessions, rpc, False))

    return poll
