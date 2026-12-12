"""Generate sample-backed chart geometry; the agent can select only candidate IDs."""
import hashlib
import json

from fastapi import HTTPException
from nasmarket_scan_native import (
    analysis_adaptive_strokes, analysis_confirmed_bars as confirmed_bars, analysis_retracement,
    analysis_stroke_preview, analysis_valid_bars as valid_bars, analysis_stroke_points,
    analysis_price_levels, analysis_price_ranges, analysis_pivots as pivots, analysis_swing_points as swing_anchors,
)
from .chart_patterns import chart_patterns

FOCUS = {'levels': '最新价附近、经价格反应验证的支撑位与压力位', 'range': '震荡区间和成交密集带', 'strokes': '按交替分型连接的参考笔',
         'fibonacci': '最近确认波段的斐波那契回撤'}
FIBONACCI_RATIOS = (0, .236, .382, .5, .618, .786, 1)
DRAW_PROMPT = (
    '为用户当前图表挑选有量价依据的画线。只从 candidates 选择符合 focus 的候选，最多 4 项。'
    '对于支撑压力，以 reference_price 为最新价。下方选有反弹证据的支撑，上方选有回落证据的压力。'
    '先看距离和独立测试次数，再看回撤或反弹幅度。可只选一侧，不把刚突破的水平直接当作反向支撑或压力。'
    '仅返回 JSON 对象 {"ids":["候选编号"]}，没有足够依据时返回 {"ids":[]}。'
    '不得修改价格或时间，不生成新坐标，不调用工具。'
)


def point(row, column):
    return {'time': row[0], 'price': row[column]}


def geometry(kind, *anchors):
    shape = {'kind': kind, 'points': list(anchors)}
    digest = hashlib.sha256(json.dumps(shape, sort_keys=True).encode()).hexdigest()[:20]
    return {'id': 'ai-' + digest, **shape}


def level_candidates(bars, reference):
    hits = analysis_price_levels(bars, reference)
    candidates = []
    for i, column, count, reaction in hits:
        level = bars[i][column]
        side, label = ('support','附近支撑') if column == 3 else ('resistance','附近压力')
        candidates.append({'id':side,'label':label,
                'evidence':f'参考价 {reference:g}，相距 {abs(reference-level)/reference:.2%}。附近有 {count} 次独立测试，'
                           f'该次测试后两根内收盘反应幅度为 {reaction:g}。',
                'lines':[geometry('horizontal', point(bars[i],column))]})
    return candidates


def _consolidation(top,bottom,upper,lower,fraction):
    return {'id':'consolidation','label':'震荡区间',
            'evidence':f'连续 12 根的振幅为 {fraction:.1%}，上沿有 {upper} 次、下沿有 {lower} 次触及。',
            'lines':[geometry('horizontal',point(top,2)),geometry('horizontal',point(bottom,3))]}


def _volume_band(bottom,top,share):
    return {'id':'volume-band','label':'成交密集带（估算）',
            'evidence':f'按 K 线典型价分为 8 档，此档占成交量 {share:.0%}。边界取档内实际收盘价，属于非逐笔估算。',
            'lines':[geometry('horizontal',point(bottom,4)),geometry('horizontal',point(top,4))]}


def range_candidates(bars):
    consolidation, band = analysis_price_ranges(bars)
    groups = []
    if consolidation is not None:
        top,bottom,upper,lower,fraction = consolidation
        groups.append(_consolidation(bars[top],bars[bottom],upper,lower,fraction))
    if band is not None:
        bottom,top,share = band
        groups.append(_volume_band(bars[bottom],bars[top],share))
    return groups


def stroke_candidates(bars):
    count, anchors = analysis_stroke_points(bars)
    if len(anchors) < 2:
        return []
    return [{'id':'swing-strokes','label':'缠论参考笔',
             'evidence':f'{len(bars)} 根已收盘 K 线经包含处理后为 {count} 根。'
                        '相邻顶、底分型之间至少留一根独立 K 线。末笔端点可随新分型延伸。',
             'lines':[geometry('trend', a, b) for a,b in zip(anchors,anchors[1:])]}]


def stroke_preview(bars, stale):
    return analysis_stroke_preview(bars, stale, stroke_candidates)


def adaptive_strokes(frame, read_older):
    return analysis_adaptive_strokes(frame, read_older, stroke_candidates)


def retracement(bars, turns):
    return analysis_retracement(bars, swing_anchors(bars, turns))


def fibonacci_for_frame(frame):
    bars = confirmed_bars(frame)
    return retracement(bars, pivots(bars))


def pattern_proposals(bars):
    result = []
    for shape in chart_patterns(bars, pivots(bars)):
        lines = [geometry('trend', *({'time':bars[i][0], 'price':p} for i,p in edge)) for edge in shape['paths']]
        result.append({'id':shape['label'], 'label':shape['label'], 'status':shape['status'],
                       'evidence':shape['status']+' · '+shape['evidence'], 'lines':lines})
    return result


def drawing_proposals(context, focus, ask, extensions='auto'):
    frame = context['frames'][0]
    bars = confirmed_bars(frame)
    if focus == 'levels':
        reference = next((r[4] for r in reversed(frame['bars']) if r[4] > 0), 0)
        context = {**context, 'reference_price':reference}
        candidates = level_candidates(bars, reference)
    elif focus == 'patterns':
        candidates = pattern_proposals(bars)
    elif focus == 'strokes':
        return stroke_preview(bars, frame['stale'])
    elif focus == 'fibonacci':
        fib = retracement(bars, pivots(bars))
        candidates = [{'id': 'fibonacci', 'label': '斐波那契回撤',
                       'evidence': '取最近一段已确认的交替高低点，按波段终点向起点计算回撤。',
                       'fibonacci': fib, 'lines': [geometry('fib', *fib['points'])]}] if fib else []
        if fib and fib['extensions'] and (extensions=='always' or extensions=='auto' and fib['extend_by_default']):
            # Native grids measure back from their second anchor. Reverse the anchors for a forward projection.
            line = geometry('fib', *reversed(fib['points']))
            line['id'] += '-ext'
            line['levels'] = [v['ratio'] for v in fib['extensions']]
            candidates.append({'id':'fib-extension', 'label':'顺势扩展',
                'evidence':'最近已收盘 K 线突破波段终点，按原方向投射。' if fib['extend_by_default'] else '手动包含，按原波段幅度沿趋势投射。',
                'fibonacci':{**fib,'levels':fib['extensions']}, 'lines':[line]})
    else:
        candidates = range_candidates(bars)
    selected = []
    if focus in ('fibonacci','patterns'):
        selected = candidates
    elif candidates:
        answer = ask(DRAW_PROMPT, {**context,'focus':FOCUS[focus],'candidates':candidates})
        try:
            clean = answer.strip()
            if clean.startswith('```') and clean.endswith('```'):
                clean = clean.split('\n',1)[1].rsplit('```',1)[0].strip()
            ids = json.loads(clean)['ids']
            allowed = {c['id'] for c in candidates}
            if not isinstance(ids,list) or len(ids)>4 or any(type(i) is not str or i not in allowed for i in ids):
                raise ValueError()
        except (ValueError, TypeError, IndexError, KeyError):
            raise HTTPException(502, 'AI 未返回有效的候选编号，请重新生成')
        selected = [c for c in candidates if c['id'] in ids]
    return {'proposals':selected, **({'candles':[r[:5] for r in bars]} if focus=='patterns' else {}), 'trace':[[r[0],r[4]] for r in bars],
            'stale':frame['stale'], 'evaluated':len(candidates)}
