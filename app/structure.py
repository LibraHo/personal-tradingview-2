"""Connect chart frames to the Rust evidence engine. No alternate production signal path."""
import json

import nasmarket_scan_native as native


def report_anchors(bars, six=False):
    chain = native.history_anchors(bars, six)
    if chain is None:
        raise ValueError('参考笔行情必须为有限数值')
    return chain


def structure_evidence(bars, anchors, frame, timezone, visible_count=None, *, visual=False, audit=False):
    result = json.loads(native.chan_report(
        bars, anchors, frame['period'], timezone == 'America/New_York',
        bool(frame.get('stale')), len(anchors) if visible_count is None else visible_count, visual, audit))
    if visible_count is None:
        result.pop('histogram', None)
    return result


class ReportContext:
    """Decorate a single native report without changing shared agent state."""
    def __init__(self, host):
        self.host = host
        self.primary = None
        self.snapshot = None
        self.review = None

    def __getattr__(self, name):
        return getattr(self.host, name)

    def review_completion(self, url, token, agent, prompt, facts, **options):
        def ask(instruction, data):
            return self.host.complete(url, token, agent, instruction, data, **options)

        if 'strokes' not in facts.get('selected_methods', []):
            return ask(prompt, facts)
        frame = facts['frames'][0]
        rows = frame['bars']
        if frame.get('stale') or len(rows) < 6:
            self.review = {'status': 'insufficient'}
        else:
            try:
                self.review = independent_review(ask, rows, facts, self.primary['six'])
            except (ValueError, TypeError, KeyError, IndexError):
                self.review = {'status': 'invalid'}
            except Exception:
                # Preserve the ordinary report when an optional provider call fails.
                self.review = {'status': 'unavailable'}
        if self.review['status'] == 'ok':
            facts['independent_review'] = self.review
            prompt += REVIEW_INSTRUCTION
        return ask(prompt, facts)

    def sample(self, body, period, limit):
        frame = self.host.sample(body, period, limit)
        if getattr(body, 'methods', None) is not None:
            if self.host.closed_tail(body, period, frame['bars'], frame):
                frame['bars'] = [*frame['bars'][-(239 if frame.get('expanded') else 79):], None]
            if period == body.period and not self.host.confirmed_bars(frame):
                from fastapi import HTTPException
                raise HTTPException(503, '主周期暂无已收盘 K 线')
            if 'strokes' not in body.methods:
                return frame
        if period == body.period and hasattr(self.host, 'stroke_analysis') and frame.get('bars'):
            self.snapshot = self.host.stroke_analysis(body, frame)
            self.primary = self.snapshot['structure']
            frame['structure'] = self.primary
            return frame
        bars = self.host.confirmed_bars(frame)
        zone = 'America/New_York' if body.symbol.startswith('US.') else 'Asia/Shanghai'
        frame['structure'] = structure_evidence(bars, report_anchors(bars, getattr(body, 'six', False)), frame, zone)
        if period == body.period:
            self.primary = frame['structure']
        return frame


PIVOT_TASK = (
    '独立识别缠论笔，只看给出的已收盘高低价，按时间升序。rows 每项为 [从0开始的序号,高,低]。'
    '先处理相邻包含，上行高低都取高，下行高低都取低。合并后三根中间的高低均高于两侧为顶，均低为底。'
    '顶底交替，笔端须为区间极值，未成反向笔前的新极值替换旧端点。返回原始影线序号。'
    '只返回 JSON {"pivots":[整数序号],"replay":[整数序号]}。无笔返回空数组。'
    '可在 replay 指定最多两个有疑问的截止序号，系统会截断到该根重算当时可见的笔。禁止调用外部工具。'
)
REVIEW_INSTRUCTION = (
    'independent_review 是同一主周期样本的独立初选和程序复核。model 与 engine 是从0开始的端点序号，'
    'replay 是截止指定序号的重算结果。结合原始高低价、极值更新和回放解释最近一处分歧，'
    '说明采纳、修正或证据不足。两者一致只表示端点一致。完整历史的 structure 另有预热，信号只按其状态解读。'
    '三笔重叠下界取三笔低点最大值，上界取高点最小值，下界须小于上界。'
    '背驰对比同向进入和离开中枢的 MACD 柱面积，创极值且面积缩小才考虑，盘整背驰不能直接当作一类点。'
)


def independent_review(ask, rows, facts, six):
    rule = ('两分型中心间隔至少3根索引，完整分型价格区间不得互相包含。'
            if six else '两分型中心在合并序列中的索引差至少4。')
    answer = ask(PIVOT_TASK + rule, {
        'symbol': facts['symbol'], 'period': facts['primary'],
        'rows': [[i, row[2], row[3]] for i, row in enumerate(rows)],
    }).strip()
    if answer.startswith('```') and answer.endswith('```'):
        answer = answer[3:-3].removeprefix('json').strip()
    data = json.loads(answer)
    if not isinstance(data, dict):
        raise ValueError('invalid pivot response')
    model = data['pivots']
    replay = data.get('replay', [])
    for seq in (model, replay):
        if not isinstance(seq, list) or any(type(i) is not int or not 0 <= i < len(rows) for i in seq):
            raise ValueError('invalid index')
    if model != sorted(set(model)) or len(model) == 1 or len(replay) > 2:
        raise ValueError('invalid pivot order or replay count')

    def pivots(window):
        return [i for i, _ in report_anchors(window, six)]

    engine = pivots(rows)
    differences = sorted(set(model) ^ set(engine))
    checks = dict.fromkeys(replay)
    if differences:
        checks.setdefault(min(differences[-1] + 1, len(rows) - 1), None)
    return {
        'status': 'ok', 'count': len(rows), 'model': model, 'engine': engine,
        'matched': len(set(model) & set(engine)),
        'differences': [{'index': i, 'time': rows[i][0], 'source': 'model' if i in model else 'engine'}
                        for i in differences],
        'replay': [{'end': i, 'pivots': pivots(rows[:i+1])} for i in checks if i >= 5],
    }
