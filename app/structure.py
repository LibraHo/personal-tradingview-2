"""Connect chart frames to the Rust evidence engine. No alternate production signal path."""
import json

import nasmarket_scan_native as native


def report_anchors(bars, six=False):
    chain = native.history_anchors(bars, six)
    if chain is None:
        raise ValueError('参考笔行情必须为有限数值')
    return chain


def structure_evidence(bars, anchors, frame, timezone, visible_count=None):
    result = json.loads(native.chan_report(
        bars, anchors, frame['period'], timezone == 'America/New_York',
        bool(frame.get('stale')), len(anchors) if visible_count is None else visible_count))
    if visible_count is None:
        result.pop('histogram', None)
    return result


class ReportContext:
    """Decorate a single native report without changing shared agent state."""
    def __init__(self, host):
        self.host = host
        self.primary = None

    def __getattr__(self, name):
        return getattr(self.host, name)

    def sample(self, body, period, limit):
        frame = self.host.sample(body, period, limit)
        if period == body.period and hasattr(self.host, 'stroke_analysis') and frame.get('bars'):
            self.primary = self.host.stroke_analysis(body, frame)['structure']
            frame['structure'] = self.primary
            return frame
        bars = self.host.confirmed_bars(frame)
        zone = 'America/New_York' if body.symbol.startswith('US.') else 'Asia/Shanghai'
        frame['structure'] = structure_evidence(bars, report_anchors(bars, getattr(body, 'six', False)), frame, zone)
        if period == body.period:
            self.primary = frame['structure']
        return frame
