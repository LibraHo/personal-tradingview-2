"""On-demand multi-timeframe chart analysis for the authenticated chart."""
import json
import sys
from nasmarket_scan_native import analysis_watch, analysis_report, analysis_periods, analysis_recent, analysis_indicator_snapshot, analysis_sample
import os
from datetime import datetime, timezone
from typing import Literal, get_args
from urllib import parse, request

from fastapi import Header, HTTPException, Query
from fastapi.responses import JSONResponse
from pydantic import Field

from .analysis_drawings import adaptive_strokes, drawing_proposals, fibonacci_for_frame, confirmed_bars, pattern_proposals
from .analysis_archive import ReportArchive, timestamp
from .agent_client import complete
from .agent_settings import active_config
from .indicators import calculate, check_inputs
from .ledger import Input, PlanPeriod, transaction
from .radar import SYMBOL


PERIODS = get_args(PlanPeriod)
LONG = {'1d', '1w', '1mo'}
IndicatorName = Literal['SMA', 'EMA', 'MACD', 'RSI', 'BOLL', 'ATR', 'VOLUME', 'VORTEX', 'CHIEF_RESONANCE_PANE']
INDICATOR_LABELS = {'SMA':'MA（5/10/20）', 'EMA':'EMA（5/10/20）', 'MACD':'MACD（12/26/9）',
                    'RSI':'RSI（14）', 'BOLL':'布林带（20, 2）', 'ATR':'ATR（14）',
                    'VOLUME':'成交量与均量（14）', 'VORTEX':'Vortex（14）', 'CHIEF_RESONANCE_PANE':'主力共振 · 副图（不复权）'}
local_bar_reader = None
COLUMNS = ('time', 'open', 'high', 'low', 'close', 'volume')
PROMPT = (
    '以中文分析给定标的最新盘面，主周期是 primary。仅根据所附各周期 OHLCV 和已计算的指标数据，'
    '先概括主周期走势和成交量变化（成交量缺失时说明原因），再结合较高周期说明趋势一致或分歧、关键价位和后续观察条件。'
    '引用具体周期、价量或时间作为依据。同周期、可比时段内比较成交量，不直接比较不同周期总量。'
    '每组最后一根可能尚未收盘，其成交量可能不完整。时间戳为 UTC 秒，按给定时区解释。'
    '说明已选择指标的最新读数和变化，缺失的读数不可推断。文字分析讨论量价、指标、结构和观察条件，不计算或讨论斐波那契回撤、扩展。'
    '逐周期解读 patterns 中的 W 底、M 顶、多重顶底、旗形和支撑压力趋势线。引用锚点时间、颈线或边界、确认状态。候选不可写成已突破。未检出时简述，不自行补造形态。'
    '标明缺失周期、过期缓存和样本不足对结论的影响，不编造行情，不调用工具。使用简短中文段落。'
)


class Chart(Input):
    adjustment: Literal['none'] | None = None
    symbol: str = Field(pattern=SYMBOL.pattern, max_length=32)
    period: PlanPeriod
    mode: Literal['regular', 'extended', 'all'] = 'regular'


class AnalysisRequest(Chart):
    indicators: list[IndicatorName] = Field(default_factory=list, max_length=len(INDICATOR_LABELS))
    watch_instruction: str | None = Field(default=None, min_length=1, max_length=1200)
    drawing_focus: Literal['levels', 'range', 'strokes', 'fibonacci', 'patterns'] | None = None
    extensions: Literal['auto','always','off'] = 'auto'
    references: list[PlanPeriod] | None = Field(default=None, max_length=3)


def reference_periods(chart):
    return analysis_periods(chart, PERIODS)


def recent_bars(symbol, period, mode, limit, adjustment=None):
    return analysis_recent(sys.modules[__name__], symbol, period, mode, limit, adjustment)


def read_analysis_bars(params):
    if local_bar_reader is not None:
        return local_bar_reader(params)
    base = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
    path = '/api/bars/older' if 'before' in params else '/api/bars'
    query = parse.urlencode(params)
    with request.urlopen(base + path + '?' + query, timeout=45) as response:
        return json.load(response)


def indicator_snapshot(rows, names):
    return analysis_indicator_snapshot(sys.modules[__name__], rows, names)


def sample(chart, period, limit, before=None):
    return analysis_sample(sys.modules[__name__], chart, period, limit, before)


def watch_draft(body, generate):
    from .scan_api import Plan
    from . import scan_engine
    return analysis_watch(body, generate, Plan, scan_engine)


def install(app, connect_db, path='/api/trade/market-analysis', synchronous=True, *, archive_path=None, market_db=False):

    def config():
        with transaction(connect_db) as db:
            return active_config(db)

    @app.get(path, summary='查看盘面分析可用状态和参考周期')
    def options(symbol: str, period: PlanPeriod):
        if not SYMBOL.fullmatch(symbol):
            raise HTTPException(422, '无效的图表标的')
        higher, defaults = reference_periods(Chart(symbol=symbol, period=period))
        provider, url, token, _ = config()
        return {'enabled': provider == 'openclaw' and bool(url and token),
                'higher': higher, 'defaults': defaults, 'indicators': INDICATOR_LABELS}

    @app.get(path + '/fibonacci', summary='计算指定周期最近确认波段的斐波那契回撤')
    def fibonacci(symbol: str, period: PlanPeriod, mode: Literal['regular','extended','all'] = 'regular'):
        if not SYMBOL.fullmatch(symbol):
            raise HTTPException(422, '无效的图表标的')
        frame = sample(Chart(symbol=symbol, period=period, mode=mode), period, 80)
        if not frame['bars']:
            raise HTTPException(503, frame['issue'])
        return {'fibonacci': fibonacci_for_frame(frame), 'stale': frame['stale']}

    def analyze(body: AnalysisRequest):
        return analysis_report(sys.modules[__name__], body, config)

    # Keep the original authenticated API for existing callers. Browser jobs also
    # work through remote-access proxies with short response timeouts.
    if synchronous:
        app.post(path, summary='使用当前 AI 助手分析多周期量价数据')(analyze)
    from .analysis_jobs import AnalysisJobs
    jobs = AnalysisJobs()
    archive = ReportArchive(connect_db, archive_path, market_db)
    archive_key = Header(alias='X-Analysis-Archive', pattern=r'^[a-f0-9]{64}$')

    @app.get(path + '/archive', summary='按完成时间查看分析归档')
    def history(owner: str = archive_key, before: int = Query(2**63-1, ge=1, le=2**63-1)):
        return JSONResponse(archive.page(owner, before), headers={'Cache-Control':'private, no-store'})

    @app.get(path + '/archive/{job_id}', summary='打开已归档的分析')
    def archived(job_id: str, owner: str = archive_key):
        result = archive.get(owner, job_id)
        if result is None:
            raise HTTPException(404, '没有找到这份归档')
        return JSONResponse(result, headers={'Cache-Control':'private, no-store'})

    @app.post(path + '/jobs', status_code=202, summary='开始盘面分析')
    def submit(body: AnalysisRequest, owner: str | None = Header(None, alias='X-Analysis-Archive', pattern=r'^[a-f0-9]{64}$')):
        if owner and not body.drawing_focus and not body.watch_instruction:
            started = timestamp()
            return jobs.submit(analyze, body, lambda key, result: archive.save(owner, key, body, started, result))
        return jobs.submit(analyze, body)

    @app.get(path + '/jobs/{job_id}', summary='读取本次盘面分析')
    def poll(job_id: str):
        return jobs.result(job_id)
