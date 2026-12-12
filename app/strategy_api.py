"""Small bounded monitor scheduler inside the TLS trading gateway."""
import asyncio
import os
import time
from fastapi import HTTPException, Request
from nasmarket_scan_native import (
    StrategyCommands, strategy_market_evaluate, strategy_poll_failure,
    strategy_poll_signal, strategy_poll_receipt,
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
        cfg = commands.checked(body)
        try:
            return await market_evaluate(cfg)
        except ValueError as exc:
            raise HTTPException(400,str(exc))

    @app.post('/api/trade/strategies/start')
    async def start(body:dict):
        ticket, value = commands.begin_start(body, app.state)
        if ticket is None:
            return value
        try:
            baseline = await market_evaluate(value, True)
        except ValueError as exc:
            raise HTTPException(400,str(exc))
        return commands.finish_start(ticket, baseline, app.state)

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
        ticket, account, env = commands.begin_arm(body)
        grant = await rpc('strategy_authorize', owner, account, env)
        return commands.finish_arm(ticket, owner, grant, time.time)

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
        for item_value in store.list():
            if not item_value['enabled']:continue
            sid=item_value['id'];cfg=item_value['config']
            try:
                result=await market_evaluate(cfg,True)
                pending = strategy_poll_signal(store, sessions, item_value, result, PERIOD_SECONDS, time.time)
                if pending is None:
                    continue
                side, arm_value, stamp = pending
                operation = await rpc('strategy_execute', arm_value['owner'], cfg, side, result, arm_value)
                strategy_poll_receipt(store, sid, cfg, arm_value, stamp, operation)
            except Exception as exc:
                strategy_poll_failure(store, sid, exc, HTTPException)
    app.state.strategy_poll_once=poll_once
    async def poll():
        while True:
            await poll_once()
            await asyncio.sleep(15)
    return poll
