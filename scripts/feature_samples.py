"""Generate the offline preview through the report and daily snapshot code paths."""
from datetime import datetime
import json
import sqlite3
from types import SimpleNamespace
from zoneinfo import ZoneInfo
from app.structure import structure_evidence, report_anchors
from app.industry_liquidity import collect, history


def chart():
    pivots = [111,120,110,118,108,112,95,101,91,97,89,95,92,110,105,114]
    values = [a+(b-a)*i/5 for a,b in zip(pivots,pivots[1:]) for i in range(5)]
    start = int(datetime(2026,12,11,9,30,tzinfo=ZoneInfo('America/New_York')).timestamp())
    bars = [[start+300*i,values[max(i-1,0)],v+.25,v-.25,v,1000] for i,v in enumerate(values)]
    for r in bars:
        r[1] = r[4]-.05
    bars[-2][2:]=[111,106,109,2340]
    bars[-1][1:]=[109,113,108.8,112.5,1920]
    return structure_evidence(bars,report_anchors(bars),dict(period='5m'),'America/New_York')


def industry():
    db = sqlite3.connect(':memory:')
    labels = ['半导体','软件服务','电力设备','证券','汽车零部件','工业金属','家用电器']
    days = [2,3,4,7,8,9,10,11]
    calendar = SimpleNamespace(days=lambda _: {f'2026-12-{d:02d}':'WHOLE' for d in days})
    def heatmap(*args):
        return dict(source='模拟数据',rows=[
            dict(symbol=str(i),name=name,turnover=100000000*(670-54*i+((day+i*5)*43)%197))
            for i,name in enumerate(labels)])
    service=SimpleNamespace(db=lambda:db,calendar=calendar,radar=SimpleNamespace(heatmap=heatmap))
    for day in days:
        collect(service,'CN',datetime(2026,12,day,15,15,tzinfo=ZoneInfo('Asia/Shanghai')))
    data=history(service.db,'CN')
    db.close()
    return data


if __name__=='__main__':
    print(json.dumps(dict(chart=chart(),industry=industry()),allow_nan=False))
