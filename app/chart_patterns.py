"""Recent price-pattern candidates from confirmed high/low pivots. Coordinates use bar indices here."""
from statistics import median


try:
    from nasmarket_scan_native import price_patterns as _native_patterns
except ImportError:
    _native_patterns = None


def chart_patterns(bars, turns):
    shapes = _native_patterns(bars, turns) if _native_patterns is not None else None
    if shapes is None:
        return _python_patterns(bars, turns)

    def point(anchor):
        index, wick, computed = anchor
        return (index, bars[wick[0]][wick[1]] if wick is not None else computed)

    patterns = []
    for label, status, count, level, edges in shapes:
        if label.endswith('旗形'):
            evidence = f'旗杆幅度 {level:.4g}，整理区两侧反向倾斜。'
        elif label.endswith('趋势线'):
            evidence = f'{count} 个转折点触及趋势线，末端参考价 {level:.4g}。'
        else:
            evidence = f'{count} 个相近的转折点，颈线 {level:.4g}。'
        patterns.append(dict(label=label, status=status, evidence=evidence,
                             paths=[(point(a), point(b)) for a, b in edges]))
    return patterns


def _python_patterns(bars, turns):
    if len(bars) < 12:
        return []
    volatility = median(max(bars[i][2], bars[i-1][4]) - min(bars[i][3], bars[i-1][4]) for i in range(max(1,len(bars)-15),len(bars)))
    if volatility <= 0:
        return []
    patterns = []
    for sign, column, label in ((1, 3, '底'), (-1, 2, '顶')):
        indices = [i for i, col in turns if col == column]
        price = lambda i: bars[i][column]
        other = 5 - column
        for end in reversed(range(1, len(indices))):
            last = indices[end]
            if len(bars)-1-last > 18:
                break
            touches = [last]
            middle = []
            for earlier in reversed(indices[:end]):
                after = touches[0]
                values = [price(i) for i in [earlier, *touches]]
                if after-earlier < 4 or max(values)-min(values) > volatility:
                    break
                peak = max(range(earlier+1, after), key=lambda i:sign*bars[i][other])
                if sign*bars[peak][other]-max(sign*v for v in values) < 1.6*volatility:
                    break
                middle.insert(0, peak)
                touches.insert(0, earlier)
            if len(touches) < 2:
                continue
            neck = max(sign*bars[i][other] for i in middle)
            after = bars[last+1:]
            if any(sign*r[4] < min(sign*price(i) for i in touches)-volatility for r in after):
                continue
            confirmed = sign*bars[-1][4] > neck
            name = ('多重'+label if len(touches)>2 else ('W 底' if sign==1 else 'M 顶'))
            points = [(i, price(i)) for i in touches] + [(i, bars[i][other]) for i in middle]
            points.sort()
            patterns.append(dict(label=name, status='收盘突破颈线' if confirmed else '候选',
                evidence=f'{len(touches)} 个相近的转折点，颈线 {sign*neck:.4g}。',
                paths=[*zip(points,points[1:]), ((touches[0],sign*neck),(len(bars)-1,sign*neck))]))
            break
        # A trendline needs a third independent touch and no material violation.
        for end in reversed(range(2,len(indices))):
            c=indices[end]
            possible=[]
            for k,a in enumerate(indices[:end-1]):
                if c-a<8 or len(bars)-1-c>18:
                    continue
                slope=(price(c)-price(a))/(c-a)
                if sign*slope*(c-a)<volatility:
                    continue
                line=lambda i:price(a)+(i-a)*slope
                hits=[i for i in indices[k:end+1] if abs(price(i)-line(i))<=.45*volatility]
                if len(hits)<3 or any(sign*(price(i)-line(i)) < -.65*volatility for i in range(a,len(bars))):
                    continue
                possible.append((len(hits),c-a,a,line(len(bars)-1)))
            if possible:
                count,_,a,level=max(possible)
                patterns.append(dict(label='上升支撑趋势线' if sign==1 else '下降压力趋势线',status='有效测试',
                    evidence=f'{count} 个转折点触及趋势线，末端参考价 {level:.4g}。',
                    paths=[((a,price(a)),(len(bars)-1,level))]))
                break
    for side in (1,-1):
        pole_col, opposite=(2,3) if side==1 else (3,2)
        for start,col in reversed(turns):
            if col!=pole_col or start<4 or not 6<=len(bars)-1-start<=22:
                continue
            base=min(range(max(0,start-10),start),key=lambda i:side*bars[i][opposite])
            height=side*(bars[start][col]-bars[base][opposite])
            if height<4*volatility:
                continue
            same=[i for i,c in turns if i>start and c==col]
            opposed=[i for i,c in turns if i>start and c==opposite]
            if not same or len(opposed)<2:
                continue
            a,b=start,same[-1]
            c,d=opposed[0],opposed[-1]
            if not a<c<b or d<=c or b-a<4 or d-c<3:
                continue
            m=(bars[b][col]-bars[a][col])/(b-a)
            n=(bars[d][opposite]-bars[c][opposite])/(d-c)
            if side*m>=0 or side*n>=0 or abs(m-n)*max(b-a,d-c)>volatility:
                continue
            first=lambda i:bars[a][col]+m*(i-a)
            second=lambda i:bars[c][opposite]+n*(i-c)
            end=max(b,d)
            if any(side*(first(i)-second(i))<=0 or side*(bars[i][col]-first(i))>.65*volatility or side*(second(i)-bars[i][opposite])>.65*volatility for i in range(c,end+1)):
                continue
            if max(side*(bars[start][col]-bars[i][opposite]) for i in range(c,end+1))>.65*height:
                continue
            last=len(bars)-1
            if side*(bars[last][4]-second(last))<-.65*volatility:
                continue
            patterns.append(dict(label='上升旗形' if side==1 else '下降旗形',
                status='收盘突破旗面' if side*(bars[last][4]-first(last))>0 else '候选',
                evidence=f'旗杆幅度 {height:.4g}，整理区两侧反向倾斜。',
                paths=[((base,bars[base][opposite]),(a,bars[a][col])),((a,first(a)),(end,first(end))),((c,second(c)),(end,second(end)))]))
            break
    return patterns

