"""On-demand multi-timeframe chart analysis for the authenticated chart."""
import hashlib
import json
from zoneinfo import ZoneInfo
import sys
from nasmarket_scan_native import (
    analysis_bars, analysis_enqueue, analysis_fibonacci, analysis_indicator_snapshot, analysis_labels,
    analysis_options, analysis_periods, analysis_recent, analysis_report, analysis_sample, analysis_watch,
)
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
from .structure import ReportContext, report_anchors, structure_evidence
from .agent_settings import active_config
from .indicators import calculate, check_inputs
from .ledger import Input, PlanPeriod, transaction
from .radar import SYMBOL


PERIODS = get_args(PlanPeriod)
LONG = {'1d', '1w', '1mo'}
IndicatorName = Literal['SMA', 'EMA', 'MACD', 'RSI', 'BOLL', 'ATR', 'VOLUME', 'VORTEX', 'CHIEF_RESONANCE_PANE']
INDICATOR_LABELS = analysis_labels()
local_bar_reader = None
COLUMNS = ('time', 'open', 'high', 'low', 'close', 'volume')
DIVERGENCE = (
    'structure.analysis 为新笔锁定证据，和主图参考路径分开。known_bar 是确认K线标签，须等收盘，time 是历史极值。'
    '只有 signals 中 confirmed 表示锁定，invalid、stale、unverified 不可用。参考周期与递归层级分开，缺数据不推断。'
    '按 divergence.history 与 watch 单列背驰。side 为 top 顶或 bottom 底，trend 为真表示两中枢迁移的趋势近似，否则为盘整近似。'
    'history 中 candidate 有反向笔，pending 待反向笔，invalid 和 stale 不可用。比较 from 至 to 的 base 与 start 至 pivot 的 area（同向 MACD 柱面积）。'
    'watch 仅为条件推演，写出突破或跌破 threshold、同向面积小于 base、反向笔出现的必要条件。'
    'forming 仅暂时满足，watch 尚缺条件，strong 面积已不弱，next 等待新一段重新计算。缺数据不补造，不把背驰等同反转或买卖点。'
)
PROMPT = (
    DIVERGENCE +
    '以中文分析给定标的最新盘面，主周期是 primary。仅根据所附各周期 OHLCV 和已计算的指标数据，'
    '先概括主周期走势和成交量变化（成交量缺失时说明原因），再结合较高周期说明趋势一致或分歧、关键价位和后续观察条件。'
    '引用具体周期、价量或时间作为依据。同周期、可比时段内比较成交量，不直接比较不同周期总量。'
    '每组最后一根可能尚未收盘，其成交量可能不完整。时间戳为 UTC 秒，按给定时区解释。'
    '说明已选择指标的最新读数和变化，缺失的读数不可推断。文字分析讨论量价、指标、结构和观察条件，不计算或讨论斐波那契回撤、扩展。'
    '逐周期解读 patterns 中的 W 底、M 顶、多重顶底、旗形、支撑压力趋势线、杯形或杯柄形、吞没和顶底分型。区分局部与主要结构，单点标注不作交易信号。引用锚点时间、颈线或边界、确认状态。候选不可写成已突破。未检出时简述，不自行补造形态。'
    '所有点均为回看结构，evaluated_at 为本次评估时点，opposite_time 仅为反向端点时间。禁止按拐点价格假定成交，禁止承诺收益或方向。只有 candidates 是可复核候选。observations 中 pending 尚缺反向笔，invalid 已失效，stale 缓存过期，unverified 缺依据，不可写成有效信号。basis 是当时中枢，拐点时间不代表当时可知。'
    '逐周期使用 structure，以 as_of 为准。主周期展示最近参考平台的初始三笔重叠。三类候选的 boundary 是当时边界，不可用后续重叠替代。platforms 为三笔重叠形成的参考平台，start/end/index 为 strokes 从零开始的下标。'
    '这里以笔近似次级别走势，不能宣称已确认严格递归中枢。先给出周期、证据和不足。按参考中枢上下沿判断离开、回试和重返，外围极值仅用于描述波动，重合时合并解释，不可重复计为共振。'
    '三买三卖必须复核离开方向、首次次级别回试与原中枢边界，普通分型和中枢内震荡不能当作三买三卖。'
    '单列「缠论结构」。列出震荡区间（平台内各笔端点的最低至最高）、参考中枢（平台三笔重叠区间）的上下沿、所处位置和一二三类买卖候选的时间、价位与失效条件。仅按 candidates 解读，不补造。'
    '一类为两平台同向迁移后创新极值且同向 MACD 面积减弱，二类包括一类后的首次回试和经一分钟结构复核的转折回试，三类为离开后首回试不入平台。均属笔级近似。'
    'volume 按时间排列，multiple 为相对同周期同交易时段前最多20根成交量中位数的倍数，body 是实体占振幅比例，close_position 从最低0到最高1。'
    '结合量倍数、收盘位置和平台边界解释分歧转一致、一致转分歧或状态延续，区分放量滞涨、下跌承接与方向延续，不能由单根断言资金意图。'
    '主周期优先按 branches 分别推演先上和先下，再区分未离开、离开后返回、首次回试不回。结合 last_range 和收盘区分影线与次级别离开。背驰只依据 divergence 判断，不预设反转。B3/S3 推演不算已出现的信号。无 branches 时参考 paths。不得编造目标价、时间或概率。'
    '标明缺失周期、过期缓存和样本不足对结论的影响，不编造行情，不调用工具。使用简短中文段落。'
)


class Chart(Input):
    six: bool = False
    chan_policy: Literal['early', 'balanced', 'strict'] = 'balanced'
    adjustment: Literal['none'] | None = None
    symbol: str = Field(pattern=SYMBOL.pattern, max_length=32)
    period: PlanPeriod
    mode: Literal['regular', 'extended', 'all'] = 'regular'


class AnalysisRequest(Chart):
    methods: list[Literal['strokes','patterns','levels','range','gaps','fibonacci','ai_trend']] | None = Field(default=None, max_length=7)
    supplemented: bool = False
    chan_review: bool = False
    preflight: bool = False
    expanded: bool = False
    structure_key: str | None = Field(default=None, pattern=r'^[a-f0-9]{64}$')
    indicators: list[IndicatorName] = Field(default_factory=list, max_length=len(INDICATOR_LABELS))
    watch_instruction: str | None = Field(default=None, min_length=1, max_length=1200)
    drawing_focus: Literal['levels', 'range', 'strokes', 'fibonacci', 'patterns', 'ai_trend'] | None = None
    extensions: Literal['auto','always','off'] = 'auto'
    references: list[PlanPeriod] | None = Field(default=None, max_length=3)


def reference_periods(chart):
    higher, defaults = analysis_periods(chart, PERIODS)
    if getattr(chart, 'methods', None) is not None:
        return comparison_periods(chart), defaults
    return higher, defaults


def comparison_periods(chart):
    primary = '1d' if chart.period == '240m' and not chart.symbol.startswith('US.') else chart.period
    return [p for p in PERIODS if p != primary and (p != '240m' or chart.symbol.startswith('US.'))]


def recent_bars(symbol, period, mode, limit, adjustment=None):
    return analysis_recent(sys.modules[__name__], symbol, period, mode, limit, adjustment)


def read_analysis_bars(params):
    return analysis_bars(sys.modules[__name__], params)


def _read_remote(url, timeout):
    with request.urlopen(url, timeout=timeout) as response:
        return json.load(response)


def indicator_snapshot(rows, names):
    return analysis_indicator_snapshot(sys.modules[__name__], rows, names)


def sample(chart, period, limit, before=None):
    expanded = getattr(chart, 'expanded', False) and before is None
    count = (240 if period == chart.period else 80) if expanded else limit
    frame = analysis_sample(sys.modules[__name__], chart, period, count, before)
    if expanded:
        frame['expanded'] = True
    return frame


def data_check(body):
    from nasmarket_scan_native import sample_issues, analysis_valid_bars
    higher, _ = reference_periods(body)
    refs = body.references or []
    issues, counts = [], {}
    us = body.symbol.startswith('US.')
    tz = ZoneInfo('America/New_York' if us else 'Asia/Shanghai')
    for period in [body.period, *refs]:
        if period != body.period and period not in higher:
            raise HTTPException(422, '参考周期需高于主周期')
        frame = sample(body, period, 80 if period == body.period else 40)
        rows = analysis_valid_bars(frame.get('bars', []))
        wall = [int(datetime.fromtimestamp(r[0], tz).replace(tzinfo=timezone.utc).timestamp()) for r in rows]
        counts[period] = len(rows)
        reasons = sample_issues(wall, period, us, bool(frame.get('stale')), 80 if period == body.period else 40)
        if frame.get('issue'):
            reasons.append(str(frame['issue']))
        # Six strokes are a convergence check in Rust's adaptive lookback.
        # A shorter initial chain is not evidence of missing market data.
        issues.extend(f'{period} · {reason}' for reason in reasons)
    suggested = next((p for p in analysis_periods(body, PERIODS)[0] if p not in refs), None) if len(refs)<3 else None
    if not refs and suggested and not body.expanded and not body.structure_key:
        issues.append('尚无更高周期用于交叉核对')
    return dict(issues=issues, counts=counts, higher=suggested)


def watch_draft(body, generate):
    from .scan_api import Plan
    from . import scan_engine
    return analysis_watch(body, generate, Plan, scan_engine)


def closed_tail(chart, period, rows, frame=None):
    if not rows or not rows[-1]:
        return False
    from nasmarket_scan_native import chan_tail_closed
    meta = frame or {}
    mode = meta.get('mode', chart.mode)
    return chan_tail_closed(rows[-1][0], int(datetime.now(timezone.utc).timestamp()), period,
                            chart.symbol.startswith('US.'), mode == 'regular',
                            meta.get('tail_confirmed'), meta.get('tail_label'), mode == 'all')


def lower_context(chart, source, structure):
    """Fetch optional reference series only on request. Rust cuts each prefix before evaluation."""
    from nasmarket_scan_native import chan_context
    analysis = structure['analysis']
    refs = analysis['suggested_periods']
    if not analysis['pens'] or structure['stale']:
        return [dict(period=p, status='insufficient') for p in refs]
    pen = analysis['pens'][-1]
    result = []
    for period in refs:
        lower = sample(chart, period, 640)
        if lower.get('issue') or lower.get('stale') or not lower.get('bars'):
            result.append(dict(period=period, status='unavailable'))
            continue
        if lower.get('period') != period or any(source.get(k) != lower.get(k)
                                                 for k in ('mode', 'provider', 'adjustment')):
            result.append(dict(period=period, status='incompatible'))
            continue
        data = lower['bars']
        closed = data if closed_tail(chart, period, data, lower) else data[:-1]
        try:
            result.append(json.loads(chan_context(closed, period, chart.symbol.startswith('US.'),
                                                   structure['as_of'], pen['from'], pen['to'])))
        except (ValueError, TypeError, IndexError):
            result.append(dict(period=period, status='unavailable'))
    return result


def stroke_analysis(chart, frame=None, *, visual=False, audit=False, context=False, overlay_db=None):
    from nasmarket_scan_native import analysis_adaptive_strokes, stroke_candidates, analysis_geometry
    frame = dict(frame) if frame is not None else sample(chart, chart.period, 80)
    frame['chan_full'] = True
    frame['six'] = six = getattr(chart, 'six', False)
    policy = getattr(chart, 'chan_policy', 'balanced')
    rows = frame.get('bars') or []
    if closed_tail(chart, chart.period, rows, frame):
        frame['bars'] = [*rows[-(239 if frame.get('expanded') else 79):], None]
    if not confirmed_bars(frame):
        raise HTTPException(503, '当前周期暂无可用的已收盘 K 线，请稍后重试。')
    bars = []

    def build(window):
        # Keep the exact window chosen by the drawing engine, including volume.
        bars[:] = window
        return stroke_candidates(window, True) if six else stroke_candidates(window)

    def older(before, limit):
        return sample(chart, chart.period, limit, before)

    result = analysis_adaptive_strokes(frame, older, build)
    if not bars:
        raise HTTPException(503, '缺少已收盘的有效 K 线，无法计算参考笔。')
    lines = result['proposals'][0]['lines'] if result['proposals'] else []
    ends = [lines[0]['points'][0], *(line['points'][1] for line in lines)] if lines else []
    anchors = []
    if ends:
        # A flat candle can be either a high or a low. Retain the column
        # chosen by the Rust path and verify time AND price on every endpoint.
        anchors = report_anchors(bars, six)
        suffix = anchors[-len(ends):]
        if len(suffix) != len(ends) or any(
            bars[i][0] != point['time'] or bars[i][column] != point['price']
            for (i, column), point in zip(suffix, ends)
        ):
            raise HTTPException(409, '完整历史与画线端点不一致，暂停标注，请刷新行情。')
    frame['stale'] = result['stale']
    zone = 'America/New_York' if chart.symbol.startswith('US.') else 'Asia/Shanghai'
    def evidence_for_window():
        return structure_evidence(bars, anchors, frame, zone, len(ends), visual=visual, audit=audit)
    if overlay_db and visual and not audit:
        from .chan_archive import window
        evidence = window(overlay_db, chart, frame, bars, evidence_for_window)
    else:
        evidence = evidence_for_window()
    crosscheck = evidence.pop('audit', None)
    evidence.update(six=six, chan_policy=policy)
    checks = '[]'
    if policy != 'strict' and chart.period == '5m' and evidence.get('retests') and not evidence.get('stale'):
        from nasmarket_scan_native import chan_retest_checks
        minute = sample(chart, '1m', 1000)
        if (minute.get('period') == '1m' and not minute.get('issue') and not minute.get('stale')
                and all(frame.get(k) == minute.get(k) for k in ('mode', 'provider', 'adjustment'))):
            checks = chan_retest_checks(bars, minute['bars'], zone == 'America/New_York', six)
    if checks != '[]' or policy == 'early':
        from nasmarket_scan_native import chan_policy
        fields = ('retests', 'strokes', 'observations', 'candidates', 'stale')
        merged = json.loads(chan_policy(json.dumps({k: evidence[k] for k in fields}), checks, policy))
        evidence.update(merged)
    # Only the chart adds these overlays. Keep locked pen evidence in analysis.
    primary = {k: v for k, v in evidence.items() if k not in ('inclusion', 'pen_divergences')}
    snapshot = [chart.symbol, chart.mode, chart.adjustment, primary, bars]
    evidence['key'] = hashlib.sha256(json.dumps(snapshot, sort_keys=True).encode()).hexdigest()
    if getattr(chart, 'structure_key', None) and chart.structure_key != evidence['key']:
        raise HTTPException(409, '行情已变化，请重新计算参考笔后再解读。')
    result['histogram'] = evidence.pop('histogram', [])
    if context:
        evidence['analysis']['multi_timeframe'] = lower_context(chart, frame, evidence)
    result['structure'] = evidence
    if audit:
        result['audit'] = crosscheck
        result['source'] = dict(symbol=chart.symbol, period=chart.period, mode=frame['mode'],
                                provider=frame.get('provider'), adjustment=frame.get('adjustment'),
                                series_revision=frame.get('series_revision'), count=len(bars),
                                first_bar=bars[0][0], last_bar=bars[-1][0])
    if evidence['platforms']:
        z = evidence['platforms'][-1]
        start = evidence['strokes'][z['start']][0]
        for ident, label, keys in [('chan-center', '参考中枢上下沿', ('low', 'high')),
                                   ('chan-range', '平台震荡区间', ('range_low', 'range_high'))]:
            line_start = z.get('band_start', start) if ident == 'chan-center' else start
            values = [z[k] for k in keys]
            if ident == 'chan-range' and values == [z['low'], z['high']]:
                continue
            result['proposals'].append(dict(id=ident, label=label,
                evidence=f'最近平台 · {values[0]:g} – {values[1]:g}',
                lines=[analysis_geometry('horizontal', dict(time=line_start, price=v)) for v in values]))
    return result


def install(app, connect_db, path='/api/trade/market-analysis', synchronous=True, *, archive_path=None, market_db=False):

    host = sys.modules[__name__]

    def config():
        with transaction(connect_db) as db:
            return active_config(db)

    @app.get(path, summary='查看盘面分析可用状态和参考周期')
    def options(symbol: str, period: PlanPeriod):
        result = analysis_options(host, symbol, period, config)
        result['comparisons'] = comparison_periods(Chart(symbol=symbol,period=period))
        return result

    @app.get(path + '/fibonacci', summary='计算指定周期最近确认波段的斐波那契回撤')
    def fibonacci(symbol: str, period: PlanPeriod, mode: Literal['regular','extended','all'] = 'regular'):
        return analysis_fibonacci(host, symbol, period, mode)

    @app.get(path + '/structure', summary='查看已收盘 K 线的缠论参考结构')
    def structure(symbol: str = Query(pattern=SYMBOL.pattern, max_length=32),
                  period: PlanPeriod = Query(),
                  mode: Literal['regular', 'extended', 'all'] = 'regular',
                  adjustment: Literal['none'] | None = None, six: bool = False,
                  chan_policy: Literal['early', 'balanced', 'strict'] = 'balanced',
                  overlay: bool = False, context: bool = False, archive_before: int | None = Query(None, gt=0, lt=10**11)):
        chart = Chart(symbol=symbol, period=period, mode=mode, adjustment=adjustment,
                      six=six, chan_policy=chan_policy)
        if archive_before is not None and isinstance(archive_before, int):
            if not market_db or not overlay:
                raise HTTPException(404, '仅行情图支持历史结构')
            from . import main as market, chan_archive
            return JSONResponse(chan_archive.older(market, chart, archive_before), headers={'Cache-Control':'no-store'})
        if not overlay:
            return JSONResponse(stroke_analysis(chart, visual=True, context=context), headers={'Cache-Control':'no-store'})
        # Use the same frame and Rust analysis as the full report. The chart
        # already has the candles and does not consume AI drawing proposals.
        frame = sample(chart, period, 80)
        data = stroke_analysis(chart, frame=frame, visual=True, context=context,
                               overlay_db=archive_path() if market_db and archive_path else None)['structure']
        return JSONResponse(dict(structure=data, source_bar=frame['bars'][-1][0],
                                 series_revision=frame.get('series_revision')),
                            headers={'Cache-Control':'no-store'})

    def analyze(body: AnalysisRequest):
        if body.methods is not None and (body.structure_key or body.drawing_focus or body.watch_instruction
                or len(set(body.methods)) != len(body.methods)):
            raise HTTPException(422, '综合分析方法重复或请求冲突')
        if body.preflight:
            return data_check(body)
        if body.drawing_focus == 'strokes':
            result = stroke_analysis(body)
            result['references'] = []
            for period in body.references or []:
                if period not in reference_periods(body)[0]:
                    raise HTTPException(422, '请选择更高的参考周期')
                frame = sample(body, period, 40)
                bars = confirmed_bars(frame)
                zone = 'America/New_York' if body.symbol.startswith('US.') else 'Asia/Shanghai'
                result['references'].append(structure_evidence(bars, report_anchors(bars, body.six), frame, zone))
            return result
        if body.drawing_focus or body.watch_instruction:
            return analysis_report(host, body, config)
        context = ReportContext(host)
        if body.chan_review and 'strokes' in (body.methods or []):
            context.complete = context.review_completion
        if body.structure_key:
            context.PROMPT = (
                DIVERGENCE +
                '只解读主周期 structure。最多三行，每行一句，依次写结构、最近信号状态、下一步确认或失效条件。'
                '不复述图上的点位、涨跌幅、回调距离、日期或逐笔过程。仅在区分失效条件时可写一个关键边界。'
                '仅 candidates 可称候选。observations 中 pending 待确认，invalid 已失效，stale 和 unverified 不可用。'
                'minute_retest 是一分钟笔级近似，不能宣称同级一类点已成立。retests 仅为未成立的回试，tail 为未确认走势，均不作为买卖点。依据当时中枢与背驰证据判断。'
                '没有候选就说明缺少的条件。不得补造信号、预测价格、给出交易指令或调用工具。'
            )
        report = analysis_report(context, body, config)
        if body.chan_review and 'strokes' in (body.methods or []):
            report['chan_review'] = True
            if context.review and not report.get('supplement'):
                report['review'] = context.review
        if context.primary is not None and body.methods is None:
            report['structure'] = context.primary
        return report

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
        return JSONResponse(archive.detail(owner, job_id), headers={'Cache-Control':'private, no-store'})

    @app.post(path + '/jobs', status_code=202, summary='开始盘面分析')
    def submit(body: AnalysisRequest, owner: str | None = Header(None, alias='X-Analysis-Archive', pattern=r'^[a-f0-9]{64}$')):
        if body.preflight:
            return jobs.submit(analyze, body)
        if owner and (body.drawing_focus or body.structure_key) and not body.watch_instruction:
            started = timestamp()
            def save(key, result):
                kind = body.drawing_focus or 'chan'
                payload = dict(result, query_kind=kind, expanded=body.expanded, ref_periods=body.references,
                               adjustment=body.adjustment, extensions=body.extensions)
                return archive.save(owner, 'draw-'+kind+'-'+key, body, started, payload)
            return jobs.submit(analyze, body, save)
        return analysis_enqueue(host, jobs, archive, analyze, body, owner)

    @app.get(path + '/jobs/{job_id}', summary='读取本次盘面分析')
    def poll(job_id: str):
        return jobs.result(job_id)

    # Both transports must see the same bounded queue and completed reports.
    app.state.analysis_handlers = {'submit': submit, 'poll': poll, 'fibonacci': fibonacci}
    if synchronous:
        app.state.analysis_handlers['sync'] = analyze
