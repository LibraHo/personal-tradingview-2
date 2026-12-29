"""Persistent display windows. Only Rust produces anchors and structural evidence."""
from contextlib import closing
import hashlib
import json
import logging
from pathlib import Path
import sqlite3
import zlib

from fastapi import HTTPException

log = logging.getLogger(__name__)


def window(db, chart, frame, rows, calculate, *, history=False):
    # The last, potentially open, bar has already been excluded by the caller.
    if not db or frame.get('stale') or not rows or str(db) == ':memory:':
        return calculate()
    # Cache v2 uses the confirmed origin across a delayed segment breakout.
    key = json.dumps([2, chart.symbol, chart.period, chart.mode, chart.six, chart.chan_policy,
                      frame.get('provider'), frame.get('adjustment'), chart.adjustment,
                      'history' if history else 'live'], separators=(',', ':'))
    stamp = hashlib.sha256(json.dumps(rows, separators=(',', ':')).encode()).digest()
    # Replace the rolling live entry. Older windows have independent time keys.
    end = rows[-1][0] if history else 0
    path = Path(db).with_name('chan-overlays.sqlite3')
    try:
        with closing(sqlite3.connect(path, timeout=1)) as con:
            con.execute('''CREATE TABLE IF NOT EXISTS overlays (
                series TEXT, end INTEGER, digest BLOB, payload BLOB,
                PRIMARY KEY(series,end)) WITHOUT ROWID''')
            hit = con.execute('SELECT payload FROM overlays WHERE series=? AND end=? AND digest=?',
                              (key, end, stamp)).fetchone()
            if hit:
                return json.loads(zlib.decompress(hit[0]))
    except (sqlite3.Error, ValueError, zlib.error):
        log.warning('Cannot read Chan overlay, rebuilding from candles', exc_info=True)
    result = calculate()
    if result.get('stale'):
        return result
    try:
        packed = zlib.compress(json.dumps(result, separators=(',', ':'), ensure_ascii=False).encode(), 3)
        with closing(sqlite3.connect(path, timeout=1)) as con, con:
            con.execute('INSERT OR REPLACE INTO overlays VALUES (?,?,?,?)', (key, end, stamp, packed))
    except sqlite3.Error:
        log.warning('Cannot persist Chan overlay', exc_info=True)
    return result


def older(market, chart, before):
    from .structure import report_anchors, structure_evidence
    key = market.validate(chart.symbol, chart.period, chart.mode)
    with market.chart_prices(chart.symbol, chart.adjustment):
        revision = market.scope_for(chart.symbol, chart.period)
        # A real successor in this exact series proves that the preceding bar closed.
        rows = market._read_cached_bars(key, 0, 1025, before=before + 1)
        if market.scope_for(chart.symbol, chart.period) != revision:
            raise HTTPException(409, '行情版本已变化，请刷新')
    if not rows or rows[-1]['time'] != before:
        raise HTTPException(409, '历史行情尚未同步')
    bars = [[r.get(k) for k in ('time','open','high','low','close','volume')] for r in rows[:-1]
            if chart.period in ('1d','1w','1mo') or chart.mode == 'all' or
            r.get('session') == 'regular' or (chart.mode == 'extended' and r.get('session') != 'overnight')]
    if not bars:
        return dict(first=None, series_revision=revision, structure=None)
    frame = dict(period=chart.period, provider=revision.split('/')[0],
                 adjustment=revision.split('/')[1], stale=False)
    def calculate():
        anchors = report_anchors(bars, chart.six)
        evidence = structure_evidence(bars, anchors, frame,
            'America/New_York' if chart.symbol.startswith('US.') else 'Asia/Shanghai', visual=True)
        # Never carry a provisional tail or pending trade setup into a later window.
        evidence.update(tail=[], candidates=[], observations=[], retests=[])
        analysis = evidence.get('analysis') or {}
        analysis.update(previews=[], swing_candidates=[])
        evidence['segments'] = [s for s in evidence.get('segments', []) if s.get('confirmed') is not None]
        return evidence
    result = window(market.DB, chart, frame, bars, calculate, history=True)
    return dict(first=bars[0][0], series_revision=revision, structure=result)
