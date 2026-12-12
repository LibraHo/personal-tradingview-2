"""Small bounded monitor scheduler inside the TLS trading gateway."""
import asyncio
import json
import os
import time
import urllib.error
import urllib.request
from fastapi import HTTPException, Request
from nasmarket_scan_native import StrategyCommands, strategy_poll_signal, strategy_poll_receipt
from .strategy_rules import validate_strategy, PERIOD_SECONDS
from .strategy_store import StrategyStore


async def market_evaluate(config,lease=False):
    url=os.getenv('MARKET_INTERNAL_URL','http://market:8000').rstrip('/')+'/api/strategy/evaluate'
    def read():
        req=urllib.request.Request(url,data=json.dumps({'config':config,'lease':lease}).encode(),headers={'Content-Type':'application/json'})
        try:
            with urllib.request.urlopen(req,timeout=25) as response:return json.load(response)
        except urllib.error.HTTPError as exc:
            try:message=json.load(exc).get('detail','指标计算失败')
            except Exception:message='指标计算失败'
            raise ValueError(str(message))
    try:return await asyncio.to_thread(read)
    except (OSError,urllib.error.URLError) as exc:raise ValueError('行情服务暂不可用，策略未下单') from exc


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
        ticket, account, env = commands.begin_arm(body)
        owner = request.state.owner
        grant = await rpc('strategy_authorize', owner, account, env)
        return commands.finish_arm(ticket, owner, grant, time.time)

    @app.post('/api/trade/strategies/disarm')
    async def disarm(body:dict):
        return commands.disarm(body)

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
            except asyncio.CancelledError:raise
            except (ValueError,HTTPException) as exc:
                message=str(exc.detail if isinstance(exc,HTTPException) else exc)
                try:
                    store.revoke(sid)
                    if store.get(sid)['status']!=message:store.event(sid,'ERROR',message)
                except ValueError:pass
            except Exception:
                store.revoke(sid)
                try:store.event(sid,'ERROR','策略执行异常，自动执行已关闭；请核对流水')
                except Exception:pass
    app.state.strategy_poll_once=poll_once
    async def poll():
        while True:
            await poll_once()
            await asyncio.sleep(15)
    return poll
