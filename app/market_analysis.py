"""On-demand multi-timeframe chart analysis for the authenticated chart."""
import json
import math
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
    cn = not chart.symbol.startswith('US.')
    # Mainland 240m is backed by the native daily candle.
    primary = '1d' if cn and chart.period == '240m' else chart.period
    higher = list(PERIODS[PERIODS.index(primary) + 1:])
    if cn and '240m' in higher:
        higher.remove('240m')
    anchors = ['60m', '1d', '1w', '1mo']
    return higher, [period for period in anchors if period in higher][:2]


def recent_bars(symbol, period, mode, limit, adjustment=None):
    if period == '1mo':
        days = (limit + 1) * 31
    elif period == '1w':
        days = (limit + 1) * 7
    else:
        session_minutes = 390 if symbol.startswith('US.') else 240
        bars_per_session = 1 if period == '1d' else math.ceil(session_minutes / int(period[:-1]))
        days = math.ceil(limit / bars_per_session * 7 / 5) + 5
    params = dict(symbol=symbol, period=period, mode=mode, limit=limit, days=days)
    if adjustment:
        params['adjustment'] = adjustment
    return read_analysis_bars(params)


def read_analysis_bars(params):
    if local_bar_reader is not None:
        return local_bar_reader(params)
    base = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
    path = '/api/bars/older' if 'before' in params else '/api/bars'
    query = parse.urlencode(params)
    with request.urlopen(base + path + '?' + query, timeout=45) as response:
        return json.load(response)


def indicator_snapshot(rows, names):
    result = {}
    for name in dict.fromkeys(names):
        try:
            if not rows:
                raise ValueError('暂无有效 K 线')
            check_inputs(rows, name)
            values = calculate(rows, name)
            result[name] = {'time': [b['time'] for b in rows[-3:]],
                            'lines': {line: data[-3:] for line, data in values.items()}}
        except ValueError as exc:
            result[name] = {'issue': str(exc)}
    return result


def sample(chart, period, limit, before=None):
    mode = 'regular' if period in LONG or not chart.symbol.startswith('US.') else chart.mode
    item = {'period': period, 'mode': mode, 'bars': [], 'stale': False}
    try:
        names = getattr(chart, 'indicators', [])
        basis = 'none' if 'CHIEF_RESONANCE_PANE' in names else chart.adjustment
        adjustment = {'adjustment': basis} if basis else {}
        if before is None:
            data = recent_bars(chart.symbol, period, mode, limit, **adjustment)
        else:
            data = read_analysis_bars(dict(symbol=chart.symbol, period=period, mode=mode,
                                           before=before, limit=limit, **adjustment))
        accepted = []
        item.update({key: data[key] for key in ('provider','adjustment','series_revision','has_more','next_before') if key in data})
        for bar in data['bars'][-limit:]:
            if period not in LONG and (mode == 'regular' and bar['session'] != 'regular'
                                       or mode == 'extended' and bar['session'] == 'overnight'):
                continue
            row = [bar[k] for k in COLUMNS]
            if all(isinstance(v, (int, float)) and math.isfinite(v) for v in row[:-1]) and (row[-1] is None or isinstance(row[-1], (int,float)) and math.isfinite(row[-1])):
                item['bars'].append(row)
                if names:
                    accepted.append({**bar, 'symbol': chart.symbol, 'period': period,
                                     'adjustment': bar.get('adjustment', data.get('adjustment'))})
        if names:
            item['indicators'] = indicator_snapshot(accepted, names)
        item['stale'] = bool(data.get('stale'))
    except (OSError, ValueError, KeyError, TypeError, HTTPException):
        item['issue'] = '行情读取失败'
    if not item['bars'] and 'issue' not in item and 'has_more' not in item:
        item['issue'] = '暂无有效 K 线'
    return item


def watch_draft(body, generate):
    from .scan_api import Plan
    from .scan_engine import LINES, OPS, PERIODS as SCAN_PERIODS, validate_plan
    market = 'US' if body.symbol.startswith('US.') else 'CN'
    prompt = ('把用户的盯盘描述转换成一个 JSON 对象，只输出 JSON。字段为 name、periods、join（all/any）、'
              'live（盘中预览为 true，收盘确认为 false）、lookback、rules。每条规则含 left、op、right。'
              '操作数用 name、line、params 表示，常数用 {"name":"NUMBER","value":数值}。'
              'MACD 金叉/死叉分别是 macd 上穿/下穿 signal。MACD 顶背离、底背离以对应中文输出线等于1表示。MACD 顶部/底部钝化、结构、钝化消失用对应中文输出线等于1。'
              'KDJ 金叉/死叉是 k 上穿/下穿 d。默认超买为 K≥80、超卖为 K≤20，用户指定其他线或阈值时按描述。'
              '只能使用目录里的指标、输出线、运算和周期。未指定周期沿用当前周期，未指定盘中预览时使用收盘确认。'
              '无法准确表示时只返回 {"error":"原因"}。不创建任务或修改通知渠道。')
    raw = generate(prompt, {'instruction':body.watch_instruction, 'symbol':body.symbol,
                            'period':body.period, 'lines':LINES, 'operators':sorted(OPS),
                            'periods':sorted(SCAN_PERIODS)})
    try:
        raw = raw.strip().removeprefix('```json').removeprefix('```').removesuffix('```').strip()
        fields = json.loads(raw)
        if not isinstance(fields, dict) or not fields.get('rules'):
            raise ValueError('请重新描述触发条件')
        fields['scope'] = {'kind':'symbols','market':market,'symbols':[body.symbol]}
        fields.setdefault('periods', [body.period])
        plan = Plan.model_validate(fields).model_dump()
        for rule in fields['rules']:
            for operand in (rule['left'],rule['right']):
                if operand['name'] == 'NUMBER' and 'value' not in operand:
                    raise ValueError('缺少比较数值')
        return validate_plan(plan)
    except (ValueError, KeyError, TypeError) as exc:
        raise HTTPException(422, 'AI 未生成有效的盯盘条件，请补充指标、周期和阈值后重试') from exc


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
        provider, url, token, agent = config()
        if provider != 'openclaw' or not (url and token):
            raise HTTPException(409, '请先在设置中启用并配置 AI 助手')
        if body.watch_instruction:
            return watch_draft(body, lambda prompt, facts: complete(url, token, agent or 'default', prompt, facts))
        higher, defaults = reference_periods(body)
        refs = defaults if body.references is None else body.references
        if len(set(refs)) != len(refs) or any(p not in higher for p in refs):
            raise HTTPException(422, '请选择不同的更高周期')
        primary = sample(body, body.period, 80)
        if not primary['bars']:
            raise HTTPException(503, '主周期' + primary['issue'] + '，请稍后重试')
        if body.drawing_focus == 'strokes':
            return adaptive_strokes(primary, lambda before, limit: sample(body, body.period, limit, before))
        frames = [primary] + [sample(body, p, 40) for p in higher if p in refs]
        context = {'symbol': body.symbol, 'primary': body.period, 'columns': COLUMNS,
                   'as_of': datetime.now(timezone.utc).isoformat(timespec='seconds'),
                   'timezone': 'America/New_York' if body.symbol.startswith('US.') else 'Asia/Shanghai',
                   'frames': frames}
        if body.drawing_focus:
            return drawing_proposals(context, body.drawing_focus,
                                     lambda prompt, facts: complete(url, token, agent or 'default', prompt, facts), body.extensions)
        for frame in frames:
            frame['patterns'] = pattern_proposals(confirmed_bars(frame))
        report = complete(url, token, agent or 'default', PROMPT, context)
        coverage = [{'period': f['period'], 'mode': f['mode'], 'count': len(f['bars']),
                     'last': f['bars'][-1][0] if f['bars'] else None, 'stale': f['stale'],
                     'issue': f.get('issue')} for f in frames]
        return {'analysis': report, 'coverage': coverage, 'indicators': body.indicators}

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
