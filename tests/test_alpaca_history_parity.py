"""Compare Alpaca historical pages and chart bars against V1 without vendor access."""
import importlib
import json
import unittest
from datetime import date, datetime, time, timedelta, timezone

from app import alpaca_data
from test_order_preview_parity import legacy


class AlpacaHistoryParity(unittest.TestCase):
    def replay(self, module, ending, period, mode, adjustment, fault=None):
        provider = module.AlpacaData('test','test',overnight=True)
        sessions = {ending-timedelta(days=i): (time(9,30),time(13) if i==0 else time(16))
                    for i in (0,1,2,3,4,5,6,7,8) if (ending-timedelta(days=i)).weekday()<5}
        provider._sessions = lambda start,end:sessions
        requests=[]
        def read(base,path,params):
            requests.append((path,dict(params)))
            if fault is not None:
                rows=[{'t':ending.isoformat()+'T19:45:00Z','o':'10','h':11,'l':9,'c':10,'v':1}]
                if fault=='token':
                    return {'bars':{},'next_page_token': 'again'}
                if fault=='duplicate':
                    rows += rows
                if fault=='outside':
                    rows[0]['t']='1999-01-01T15:00:00Z'
                if fault=='nozone':
                    rows[0]['t']='2024-11-29T12:00:00'
                if fault in ('price','missing'):
                    rows[0]['t']=ending.isoformat()+'T15:05:00Z'
                    if fault=='price': rows[0]['o']='nan'
                    else: del rows[0]['l']
                return {'bars':{'OTHER' if fault=='wrong' else 'BRK.B':rows}}
            start=datetime.fromisoformat(params['start']).astimezone(timezone.utc)
            last=datetime.fromisoformat(params['end']).astimezone(timezone.utc)
            offset=int(params.get('page_token',0))
            total=int((last-start).total_seconds()//1800)+1
            rows=[]
            for i in range(offset,min(total,offset+85)):
                # Both feeds include out-of-session observations which must be discarded.
                t=start+timedelta(minutes=i*30)
                base=10+(i%7)+(100 if params['feed']=='boats' else 0)
                rows.append(dict(t=t.isoformat(),o=str(base),h=base+.5,l=base-.5,c=base+.25,v=None if i%19==0 else i))
            nxt=offset+len(rows)
            return {'bars':{'BRK.B':rows},'next_page_token':str(nxt) if nxt<total else None}
        provider._get=read
        try:
            bars=provider.fetch_bars(('US.BRK.B',period,mode),5,ending,adjustment)
            result=json.dumps(bars,separators=(',',':'))
        except Exception as e:
            result=type(e).__name__,str(e)
        return result,requests

    def test_daytime_overnight_paging_and_errors(self):
        old=importlib.import_module(legacy().__package__+'.alpaca_data')
        periods=['1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo']
        cases=[(ending,p,mode,adj,None) for ending in [date(2024,3,12),date(2024,11,5),date(2024,11,29)]
               for p in periods for mode in (['regular'] if p in ('1d','1w','1mo') else ['regular','extended','all'])
               for adj in ['none','qfq']]
        cases.extend((date(2024,11,29),'5m','regular','qfq',fault) for fault in
                     ['token','duplicate','outside','nozone','wrong','price','missing'])
        for case in cases:
            with self.subTest(inputs=case):
                self.assertEqual(self.replay(old,*case), self.replay(alpaca_data,*case))

    def test_snapshot_previous_close_and_corrections(self):
        v1=importlib.import_module(legacy().__package__+'.alpaca_data')
        def replay(module, data, symbols):
            adapter=module.AlpacaData('fixture','fixture')
            calls=[]
            def read(base,path,params):
                calls.append((path,params))
                return data
            adapter._get=read
            try:
                result=json.dumps(adapter.snapshots(symbols))
            except Exception as exc:
                result=(type(exc).__name__,str(exc))
            return result,calls

        bar={'t':'2024-11-29T00:00:00-05:00','c':'100'}
        for local in ['2024-11-29T06:00:00-05:00','2024-11-30T02:00:00Z',None]:
            for price in ['120',0,None,'nan',True]:
                for change in [None,'incorrect','canceled']:
                    for previous in [dict(bar,c=90),dict(bar,c=102),{**bar,'t':'2024-11-27T05:00:00Z'},{}]:
                        data={'BRK.B':{'latestTrade':{'p':price,'u':change,'t':local},'dailyBar':bar,'prevDailyBar':previous},'AAPL':{}}
                        with self.subTest(t=local,price=price,change=change,previous=previous):
                            symbols=['US.AAPL','US.BRK.B','US.AAPL']
                            self.assertEqual(replay(v1,data,symbols),replay(alpaca_data,data,symbols))
        for data,symbols in [({'OTHER':{}},['US.AAPL']),({'AAPL':{'latestTrade':{'t':'invalid'}}},['US.AAPL']),
                             ({},[]),({'AAPL':{'latestTrade':'x'}},['US.AAPL'])]:
            self.assertEqual(replay(v1,data,symbols),replay(alpaca_data,data,symbols))
