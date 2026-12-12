"""Generate sample-backed chart geometry; the agent can select only candidate IDs."""
import sys
from nasmarket_scan_native import (
    analysis_adaptive_strokes, analysis_confirmed_bars as confirmed_bars,
    analysis_stroke_preview, analysis_valid_bars as valid_bars, analysis_point as point,
    analysis_geometry as geometry, analysis_pivots as pivots, analysis_swing_points as swing_anchors,
    level_candidates, range_candidates, stroke_candidates, retracement, fibonacci_for_frame,
    analysis_patterns_for_chart, analysis_drawing_proposals,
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


def stroke_preview(bars, stale):
    return analysis_stroke_preview(bars, stale, stroke_candidates)


def adaptive_strokes(frame, read_older):
    return analysis_adaptive_strokes(frame, read_older, stroke_candidates)


def pattern_proposals(bars):
    return analysis_patterns_for_chart(bars, chart_patterns)


def drawing_proposals(context, focus, ask, extensions='auto'):
    return analysis_drawing_proposals(sys.modules[__name__], context, focus, ask, extensions)
