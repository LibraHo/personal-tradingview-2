"""Offline prefix replay. Input is a JSON list of [group, period, chronological OHLCV rows].
No remote calls, model calls, credentials or orders. Output includes aggregate counters and local 30m review cases.
"""
import collections
import json
import sys
from bisect import bisect_left
import nasmarket_scan_native as native
from chan_reference import structure_evidence as previous


def window(prefix):
    # The placeholder occupies the unclosed candle slot. Its price is never supplied.
    times = [r[0] for r in prefix]
    def older(before, count):
        end = bisect_left(times, before)
        start = max(0, end-count)
        return dict(bars=prefix[start:end], stale=False, has_more=start > 0, next_before=times[start])
    feed = dict(bars=prefix[-79:]+[None], stale=False)
    sample = []
    def draw(rows):
        sample[:] = rows
        return native.stroke_candidates(rows)
    preview = native.analysis_adaptive_strokes(feed, older, draw)
    chain = native.history_anchors(sample)
    lines = preview['proposals'][0]['lines'] if preview['proposals'] else []
    ends = [lines[0]['points'][0], *(line['points'][1] for line in lines)] if lines else []
    expected = [[sample[i][0], sample[i][k]] for i, k in chain]
    if len(expected) < 2:
        expected = []
    actual = [[p['time'], p['price']] for p in ends]
    if actual != expected or any(a['points'][1] != b['points'][0] for a,b in zip(lines, lines[1:])):
        raise AssertionError(f'incomplete or disconnected path at {prefix[-1][0]}: expected {len(expected)} endpoints, drew {len(actual)}')
    if sample != prefix[-len(sample):]:
        raise AssertionError('lookback contains a gap or data beyond the cutoff')
    return sample, chain, len(ends)


def check_geometry(sample, chain, result):
    expected = [[sample[i][0], sample[i][k]] for i, k in chain] if len(chain) >= 2 else []
    if result['strokes'] != expected:
        raise AssertionError('report and original wicks differ')
    if expected and expected[-1][0] < sample[-1][0]:
        tail = result['tail']
        by_time = {row[0]: row for row in sample}
        if tail[0] != expected[-1] or tail[-1] != [sample[-1][0], sample[-1][4]]:
            raise AssertionError('unconfirmed tail does not reach latest close')
        if result['tail_bars'] != len(sample) - 1 - chain[-1][0]:
            raise AssertionError('incorrect suffix length')
        if any(a[0] >= b[0] for a,b in zip(tail, tail[1:])):
            raise AssertionError('tail timestamps out of order')
        if any(p not in by_time[t][2:4] for t,p in tail[1:-1]):
            raise AssertionError('tail contains an unobserved price')
    divergence = result['divergence']
    for h in divergence['history']:
        assert h['from'] < h['to'] < h['start'] < h['pivot'] <= sample[-1][0]
        assert expected[h['index']] == [h['pivot'],h['price']]
        assert 0 < h['area'] < h['base']
        assert (h['price'] > h['threshold'] if h['side']=='top' else h['price'] < h['threshold'])
        if h['state']=='candidate':
            assert h['pivot'] < h['opposite'] <= sample[-1][0] and not h['invalid_at']
    for w in divergence['watch']:
        assert w['from'] < w['to'] <= sample[-1][0]
        if w['state']=='forming':
            assert w['crossed'] and 0 < w['area'] < w['base']
    for z in result['platforms']:
        a, b = z['start'], z['end']
        if z['clipped'] or not (0 <= a and a+3 <= b < len(expected)) or z['origin_time'] != expected[a][0]:
            raise AssertionError(f'invalid platform origin or extent: {z}')
        assert z['formed_bar']==expected[a+3][0]
        if z.get('entry_start') is not None:
            assert a>0 and expected[a-1][0]<=z['entry_start']<expected[a][0]
            assert z['entry_start']==next(r[0] for r in sample if r[0]>=expected[a-1][0] and r[2]>=z['low'] and r[3]<=z['high'])
        prices = [p for _, p in expected[a:b+1]]
        if (z['range_low'], z['range_high']) != (min(prices), max(prices)):
            raise AssertionError(f'outer bounds not supported by platform endpoints: {z}')
        # The initial three legs establish the overlap, extensions do not redefine it.
        spans = [sorted(pair) for pair in zip(prices[:3], prices[1:4])]
        if (z['low'], z['high']) != (max(lo for lo,_ in spans), min(hi for _,hi in spans)):
            raise AssertionError(f'wrong overlap: {z}')


def replay(group, period, rows, totals):
    assert all(a[0]<b[0] for a,b in zip(rows,rows[1:]))
    valid = native.analysis_valid_bars(rows)
    totals[group]['excluded'] += len(rows)-len(valid)
    totals[group]['samples'] += 1
    rows = valid
    seen = {}
    pending = {}
    for t in range(79,len(rows)):
        sample, chain, count = window(rows[:t+1])
        assert sample[-1][0] == rows[t][0]
        new = json.loads(native.chan_report(sample,chain,period,False,False,count))
        check_geometry(sample, chain, new)
        old = previous(sample,chain,dict(period=period),'Asia/Shanghai',count)
        totals[group]['frames'] += 1
        totals[group]['marked'] += bool(new['candidates'])
        if new['strokes'] != old['strokes']:
            raise AssertionError('endpoint mismatch')
        for version,result in [('old',old),('new',new)]:
            current = set()
            for p in result['candidates']:
                pivot,price = result['strokes'][p['index']]
                key = (version,p['kind'],pivot)
                current.add(key)
                assert pivot < p['opposite_time'] < rows[t][0]
                if version=='new' and p['kind'].startswith('一'):
                    assert p['compared_from'] < p['basis']['start'] < pivot
                    if p['basis']['start'] >= result['strokes'][0][0]:
                        assert any(h['trend'] and h['pivot']==pivot and
                                   h['from']==p['compared_from'] and abs(h['ratio']-p['area_ratio'])<=0.00051
                                   for h in result['divergence']['history'])
                if version=='new' and p['kind'].startswith('三'):
                    basis = p['basis']
                    assert basis['end'] < pivot
                    if p['kind'].endswith('买'):
                        assert p['exit_price'] > price > basis['high']
                    else:
                        assert p['exit_price'] < price < basis['low']
                if key in seen:
                    continue
                seen[key] = (t,p["invalidation"])
                names = [group, 'all',p['kind']]
                for name in names:
                    totals[name][version] += 1
                pending[key] = (t,names,p['invalidation'])
            for key,(start,names,level) in list(pending.items()):
                if key[0]!=version or t!=start+1:
                    continue
                if key not in current:
                    for name in names:
                        totals[name][version+'_gone1'] += 1
                del pending[key]
    # All decisions have now been recorded without access to their subsequent outcomes.
    for (version,kind,pivot),(t,level) in seen.items():
        direction = 1 if kind.endswith('买') else -1
        for horizon in (5,10,20):
            if t+horizon>=len(rows):
                continue
            future=rows[t+1:t+1+horizon]
            delta=direction*(future[-1][4]-future[0][1])
            invalid=any((bar[3]<=level if direction==1 else bar[2]>=level) for bar in future)
            for name in (group,'all',kind):
                counter=totals[name]
                counter[version+str(horizon)] += 1
                counter[version+'_right'+str(horizon)] += delta>0
                counter[version+'_cross'+str(horizon)] += invalid
        if group=='30m' and version=='new':
            totals[group]['cases'].append(dict(kind=kind, pivot=pivot, observed=rows[t][0],
                price=next(r[3 if direction==1 else 2] for r in rows if r[0]==pivot),
                level=level, next_open=rows[t+1][1] if t+1<len(rows) else None,
                close10=rows[t+10][4] if t+10<len(rows) else None,
                chart=[r[:5] for r in rows[max(0,t-40):t+21]]))
    totals[group]['old_only'] += sum(v=='old' and ('new',k,i) not in seen for v,k,i in seen)


if __name__ == '__main__':
    totals = collections.defaultdict(collections.Counter)
    totals['30m']['cases']=[]
    for group,period,rows in json.load(sys.stdin):
        replay(group, period, rows, totals)
    print(json.dumps(totals,ensure_ascii=False,sort_keys=True))
