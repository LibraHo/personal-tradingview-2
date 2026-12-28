"""Versioned, scoped agent API and same-origin browser scan controls."""
import asyncio
import time
from typing import Annotated, Literal
from fastapi import APIRouter, Depends, Header, HTTPException, Query, Request, Response
from fastapi.security import HTTPBearer, HTTPAuthorizationCredentials
from pydantic import BaseModel, ConfigDict, Field
from nasmarket_scan_native import (scan_monitor_views, scanner_dispatch as dispatch, allowed_scopes, scoped_require, scoped_token_read as token_scopes,
                                   scoped_token_issue, scoped_token_list, scoped_token_revoke)
from .entry_urls import event_chart_url
from nasmarket_scan_native import (
    scan_market_menu, scan_inbox, scan_event_page, scan_job_page, scan_job_response, scan_health,
    scan_sector_args, scan_sector_response, scan_bars_args, scan_token_args,
    scan_bars_response, scan_run_options, scan_run_status, scan_monitor_changes,
    scan_monitor_action, scan_monitor_detail as monitor_detail, scan_job_source,
)
from .scan_service import JobConflict, dump
from .scan_io import drive
from .monitor_validity import MAX_EXPIRY


class Operand(BaseModel):
    name: str
    line: str = ''
    params: dict[str,float] = Field(default_factory=dict)
    value: float = 6
    scale: float = 1
    offset: int = Field(default=0,ge=0,le=250)

class Rule(BaseModel):
    name: str = Field(default="",max_length=100)
    left: Operand
    op: str
    right: Operand
    period: str | None = None
    offset: int = Field(default=0,ge=0,le=250)
    temporal: str = "current"
    window: int = Field(default=1,ge=1,le=250)
    min_count: int = Field(default=1,ge=1,le=250)
    max_count: int | None = Field(default=None,ge=1,le=250)

class Plan(BaseModel):
    name: str = Field(default='新扫描方案',max_length=100)
    rules: list[Rule] = Field(min_length=1,max_length=12)
    periods: list[str] = Field(default=['1d'],min_length=1,max_length=10)
    join: str = 'all'
    lookback: int = Field(default=1,ge=1,le=50)
    live: bool = True
    scope: dict = Field(default_factory=lambda:{'kind':'all'})

class RunRequest(BaseModel):
    request_id: str | None = Field(default=None, min_length=1, max_length=128)
    force: bool = False
    reuse_seconds: int = Field(default=86400, ge=0, le=604800)


class LimitBoardStock(BaseModel):
    symbol: str
    name: str | None = None
    industry: str | None = None
    price: float | None = None
    change: float | None = Field(default=None, description='涨跌幅，%')
    streak: int | None = Field(default=None, description='连续涨停交易日数')
    reopen_count: int | None = None
    first_seal: int | None = Field(default=None, description='首次封板，北京时间 HHMMSS 数字')
    last_seal: int | None = Field(default=None, description='最近封板，北京时间 HHMMSS 数字')
    sealed_funds: float | None = Field(default=None, description='封单金额，元')
    turnover_amount: float | None = Field(default=None, description='当日成交额，元')
    turnover_pct: float | None = Field(default=None, description='换手率，%')
    float_market_cap: float | None = Field(default=None, description='流通市值，元')
    seal_to_turnover_pct: float | None = Field(default=None, description='封单金额占成交额的百分比')
    seal_to_float_pct: float | None = Field(default=None, description='封单金额占流通市值的百分比')


class LimitBoardSnapshot(BaseModel):
    trade_date: str
    dates: list[str]
    sealed: list[LimitBoardStock]
    broken: list[LimitBoardStock]
    updated: float = Field(description='抓取时间，Unix 秒')
    stale: bool
    source: str
    error: str | None = None


class IndefiniteValidity(BaseModel):
    model_config = ConfigDict(extra='forbid')
    mode: Literal['always','once']


class UntilValidity(BaseModel):
    model_config = ConfigDict(extra='forbid')
    mode: Literal['until']
    expires_at: int = Field(strict=True,gt=0,le=MAX_EXPIRY,description='截止时刻（UTC Unix 整数秒）。自该秒起停止盯盘。')


MonitorValidity = Annotated[IndefiniteValidity | UntilValidity, Field(discriminator='mode')]


class StockWatch(BaseModel):
    drawing_id: str | None = Field(default=None, min_length=1, max_length=512)
    validity: MonitorValidity = Field(default_factory=lambda: IndefiniteValidity(mode='always'),description='默认一直有效。once 在首次命中时失效，until 在截止时刻失效。')
    session_windows: dict | None = None
    schedule: dict | None = None
    push_channel_ids: list[str] | None = Field(default=None,max_length=100)
    request_id: str = Field(pattern=r'^[a-f0-9]{32}$')
    symbol: str = Field(min_length=4,max_length=32)
    plan: Plan
    interval_seconds: int = Field(default=120,ge=30,le=86400)
    event_mode: Literal['on_enter','each_bar'] = 'on_enter'


class Monitor(BaseModel):
    validity: MonitorValidity = Field(default_factory=lambda: IndefiniteValidity(mode='always'),description='默认一直有效。once 在首次命中时失效，until 在截止时刻失效。')
    session_windows: dict | None = None
    push_channel_ids: list[str] | None = Field(default=None,max_length=100)
    plan_id: str
    name: str = '后台监控'
    interval_seconds: int = Field(default=120,ge=30,le=86400)
    follow_watchlists: bool = True
    backfill: bool = False
    trading_only: bool = True
    enabled: bool = True
    event_mode: str = "on_enter"
    schedule: dict | None = None


class CreateMonitor(Monitor):
    request_id: str | None = Field(default=None,pattern=r'^[a-f0-9]{32}$')

API_SCOPES = set(allowed_scopes())
bearer = HTTPBearer(auto_error=False)


def issue_token(db_factory, name, scopes):
    return scoped_token_issue(db_factory, name, scopes, dump, time.time)


def install(app, service):
    from .market_analytics import Analytics
    analytics=Analytics(service)
    def authorize(request:Request, credential:HTTPAuthorizationCredentials|None=Depends(bearer)):
        scopes = token_scopes(service.db, credential)
        scoped_require(scopes, request.method, request.url.path, False)

    api=APIRouter(prefix='/api/v1',dependencies=[Depends(authorize)],tags=['OpenClaw market API'])
    browser=APIRouter(prefix='/api/scanner',tags=['Scanner browser'])
    def both(path,methods):
        def register(fn):
            api.add_api_route(path,fn,methods=methods)
            browser.add_api_route(path,fn,methods=methods)
            return fn
        return register

    async def invoke(fn,*args):
        try:
            value=fn(*args)
            return await value if __import__('inspect').isawaitable(value) else value
        except JobConflict as e: raise HTTPException(409,str(e)) from e
        except KeyError as e: raise HTTPException(404,'记录不存在') from e
        except ValueError as e: raise HTTPException(422,str(e)) from e

    @both('/watchlists',['GET'])
    async def watchlists(market:str|None=None):return await invoke(service.watchlists,market)

    @both('/scope-preview',['POST'])
    async def scope_preview(body:dict):
        rows=await invoke(service.resolve,body,True)
        return {'rows':rows,'total':len(rows),'market':body.get('market')}

    @both('/plans',['GET'])
    def plans():return {'items':service.list('plans')}

    @both('/plans',['POST'])
    async def create_plan(body:Plan):return await invoke(service.plan,body.model_dump())

    @both('/plans/{ident}',['GET'])
    async def get_plan(ident:str):return await invoke(service.get,'plans',ident)

    @both('/plans/{ident}',['PUT'])
    async def update_plan(ident:str,body:Plan):return await invoke(service.plan,body.model_dump(),ident)

    @both('/plans/{ident}',['DELETE'])
    def delete_plan(ident:str):
        with service.db() as db:db.execute('DELETE FROM scan_plans WHERE id=?',(ident,))
        return {'ok':True,'note':'既有监控保留创建时的方案版本'}

    @both('/plans/{ident}/copy',['POST'])
    async def copy_plan(ident:str):
        p=await invoke(service.get,'plans',ident);p['name']=p.get('name','')+' 副本'
        return await invoke(service.plan,p)

    @both('/plans/{ident}/run',['POST'])
    async def run(ident:str, request:Request, response:Response, body:RunRequest|None=None,
                  idempotency_key:str|None=Header(default=None)):
        options = (body or RunRequest()).model_dump()
        args = scan_run_options(ident, options, idempotency_key, request.url.path)
        job = await scanner_dispatch('run', args)
        scan_run_status(job, response, False)
        return job

    @both('/plans/{ident}/results',['GET'])
    async def plan_results(ident:str, max_age_seconds:int=Query(default=86400,ge=0,le=604800)):
        return await invoke(service.plan_results, await invoke(service.get, 'plans', ident), max_age_seconds)

    @both('/jobs',['GET'])
    async def jobs(market:str='', plan_id:str='', status:str='', limit:int=Query(default=100,ge=1,le=100),
                   cursor:str|None=Query(default=None,max_length=256), include_mixed:bool=False, monitor_id:str=Query(default='',max_length=128)):
        return await invoke(asyncio.to_thread, scan_job_page, service, market, plan_id, status,
                            limit, cursor, include_mixed, monitor_id)

    @api.get('/requests/{request_id}')
    async def request_receipt(request_id:str):
        return await invoke(asyncio.to_thread, scan_job_response, service, request_id, True, True)

    @both('/jobs/{ident}',['GET'])
    async def job(ident:str, summary:bool=False):
        return await invoke(asyncio.to_thread, scan_job_response, service, ident, summary, False)

    @both('/jobs/{ident}/retry',['POST'])
    async def retry(ident:str, request:Request, response:Response):
        job = await scanner_dispatch('retry', (ident, scan_job_source(request.url.path)))
        scan_run_status(job, response, True)
        return job

    @both('/jobs/{ident}/cancel',['POST'])
    async def cancel(ident:str):
        return await scanner_dispatch('control', (ident, 'cancel'))

    @both('/jobs/{ident}/pause',['POST'])
    async def pause(ident:str):
        return await scanner_dispatch('control', (ident, 'pause'))

    @both('/jobs/{ident}/resume',['POST'])
    async def resume(ident:str):
        return await scanner_dispatch('control', (ident, 'resume'))

    from .notifications import Notifications
    notification_service = Notifications(service.db)

    def monitor_rows(ident=None):
        with service.db() as db:
            return scan_monitor_views(db, ident, time.time, service.schedule_state)

    async def scanner_dispatch(method, args):
        return await drive(dispatch(service, app.state, analytics, monitor_rows,
                                    LimitBoardSnapshot, JobConflict, method, tuple(args)))

    app.state.scanner_dispatch = scanner_dispatch

    @both('/push-profiles',['GET'])
    def push_profiles():
        return {'items':notification_service.profile_choices()}

    @browser.post('/news-watch')
    async def create_news_watch(request: Request):
        if request.headers.get('sec-fetch-site') == 'cross-site' or request.headers.get('origin') != str(request.base_url).rstrip('/'):
            raise HTTPException(403, '请从行情监控页面操作')
        from .scan_news import create
        try:
            key = await invoke(asyncio.to_thread, create, service)
        except RuntimeError as exc:
            raise HTTPException(503, '新闻缓存暂不可用，请稍后重试') from exc
        return monitor_detail(monitor_rows(key))

    @both('/stock-watches',['POST'])
    async def create_stock_watch(body:StockWatch):
        return monitor_detail(await scanner_dispatch('stock', (body.model_dump(),)))

    @both('/monitors',['GET'])
    def monitors():
        return {'items':monitor_rows()}

    @both('/monitors',['POST'])
    async def monitor(body:CreateMonitor):
        return monitor_detail(await scanner_dispatch('create', (body.model_dump(),)))

    @both('/monitors/{ident}',['GET'])
    def get_monitor(ident:str):
        return monitor_detail(monitor_rows(ident))

    @both('/monitors/{ident}',['PUT'])
    async def update_monitor(ident:str, body:dict):
        updates = await invoke(scan_monitor_changes, service, ident, body, Monitor)
        return monitor_detail(await scanner_dispatch('edit', (ident, updates)))

    @both('/monitors/{ident}',['DELETE'])
    async def delete_monitor(ident:str):
        return await scanner_dispatch('delete', (ident,))

    @both('/monitors/{ident}/{action}',['POST'])
    async def monitor_action(ident:str,action:str):
        return monitor_detail(await scanner_dispatch('enabled', (ident, scan_monitor_action(action))))

    @browser.get('/inbox')
    def inbox():
        return scan_inbox(service.db, 0, 0)

    @browser.post('/inbox')
    def update_inbox(field: Literal['read', 'clear'], cursor: int = Query(gt=0, le=9007199254740991)):
        return scan_inbox(service.db, cursor, cursor if field == 'clear' else 0)

    @both('/events',['GET'])
    def events(after:int=0,limit:int=100,monitor_id:str='',symbol:str='',confirmation:str='',market:str='',period:str='',plan_id:str='',before:int|None=None):
        return scan_event_page(service, after, limit, (monitor_id, symbol, market, period, plan_id, confirmation),
                               event_chart_url, before)

    @both('/health',['GET'])
    def health():
        return scan_health(service)

    from .market_analysis import Chart, PlanPeriod, SYMBOL, stroke_analysis

    @api.get('/chan', summary='缠论主图结构、逐笔证据与延后确认复核')
    def chan(symbol: str = Query(pattern=SYMBOL.pattern, max_length=32),
             period: PlanPeriod = Query(), mode: Literal['regular','extended','all'] = 'regular',
             adjustment: Literal['none'] | None = None, six: bool = False, context: bool = False):
        from fastapi.responses import JSONResponse
        chart = Chart(symbol=symbol, period=period, mode=mode, adjustment=adjustment,
                      six=six, chan_policy='strict')
        report = stroke_analysis(chart, visual=True, audit=True, context=context)
        return JSONResponse({k: report[k] for k in ('source', 'structure', 'audit', 'lookback')},
                            headers={'Cache-Control': 'private, no-store'})

    @api.get('/markets')
    def markets():
        return scan_market_menu(service.market_sources())

    @api.get('/sectors')
    async def sectors(market:str='CN',kind:str='industry',page:str='',q:str=''):
        result = await scanner_dispatch('sector', scan_sector_args(market, kind, page))
        return scan_sector_response(result, q)

    @api.get('/sectors/heatmap')
    async def heatmap(market:str='CN',kind:str='industry',page:str=''):
        return await scanner_dispatch('sector', ('heatmap', market, kind, page))

    @api.get('/sectors/members')
    async def members(symbol:str):
        return await scanner_dispatch('sector', ('members', symbol))

    @api.get('/emotion')
    async def emotion(market:str='CN',symbol:str=''):
        return await scanner_dispatch('sector', ('emotion', market, symbol))

    @api.get('/limit-up', summary='沪深 A 股打板行情', response_model=LimitBoardSnapshot, response_model_exclude_unset=True)
    @app.get('/api/radar/limit-up', summary='沪深 A 股打板行情', response_model=LimitBoardSnapshot, response_model_exclude_unset=True)
    async def limit_board(day:str|None=Query(default=None, description='最近五个交易日之一，格式 YYYY-MM-DD，默认最新交易日')):
        """返回去重的封板和炸板名单。行情缺失字段为 null；上游失败时，可用的同日缓存会标记 stale 并附 error。"""
        return await scanner_dispatch('limit_board', (day,))

    @api.get('/emotion/analytics')
    @app.get('/api/radar/analytics')
    async def emotion_analytics(market:str='CN',refresh:bool=False):return await scanner_dispatch('analytics', (market, refresh))

    @api.get('/bars')
    async def bars(symbol:str, period:str='1d'):
        rows, route = await scanner_dispatch('bars', scan_bars_args(symbol, period))
        return scan_bars_response(rows, route)

    @api.get('/quotes')
    async def quotes(symbols:str):return await service.main.quotes(symbols)

    @api.get('/tokens')
    def tokens():
        return scoped_token_list(service.db, False)

    @api.post('/tokens')
    def token(body:dict):
        try:return issue_token(service.db, *scan_token_args(body))
        except ValueError as e:raise HTTPException(422,str(e))

    @api.delete('/tokens/{ident}')
    def revoke(ident:str):
        return scoped_token_revoke(service.db, ident, False)

    app.include_router(api);app.include_router(browser)
