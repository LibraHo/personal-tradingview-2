"""Replay read-only Alpaca reference requests and malformed responses against V1."""
import importlib
from datetime import date, datetime
import unittest
from unittest.mock import patch

from app import alpaca_data
from test_order_preview_parity import legacy


class AlpacaReferenceParity(unittest.TestCase):
    def replay(self, module):
        provider=module.AlpacaData('fixture','fixture',feed='sip')
        records=[{'symbol':s,'name':n} for s,n in [
            ('AAPL','Apple'),('BRK.B','Berkshire'),('B','İstanbul'),('ABC','ÄPFEL Straße Σ'),
            ('AB','Alpha'),('A','alpha'),('BRK.B','更新名称'),('ABCD','AAPl'),('A.','尾点'),
            ('ABCDEFGHIJKL','长代码'),('ABCDEFGHIJKLM','过长'),('1A','数字'),('中','不匹配'),('A.B','')]]
        key='8324259f-fe62-41af-9be8-0420642197ad'
        calendar=[{'date':d,'open':a,'close':b} for d,a,b in [
            ('2024-11-29','09:30','13:00'),('2024-11-27','09:30','16:00'),
            ('2024-11-27','09:30:00','13:00:00'),('2025-01-01','08:00','16:00')]]
        replies={
            '/v2/assets':records,'/v2/calendar':calendar,
            '/v2/watchlists':[{'id':key.upper(),'name':'组一'},{'id':'{'+key+'}','name':'组二'}],
            '/v2/watchlists/'+key:{'assets':[{'class':'crypto'},{'class':'us_equity','symbol':'B'},
                {'class':'us_equity','symbol':'B'},{'class':'us_equity','symbol':'BRK.B'}]}}
        calls=[]
        def request(base,path,params=None):
            calls.append((base,path,params))
            return replies[path]
        provider._get=request
        results=[]
        def run(fn,*args):
            calls.clear()
            try:
                value=fn(*args)
            except Exception as e:
                value=(type(e).__name__,str(e))
            results.append((value,calls[:]))
        with patch.object(module,'datetime',wraps=datetime) as clock:
            clock.now.return_value=datetime(2024,11,30,tzinfo=module.ET)
            for q in ('','US.','a','AAPL','US.b','us.us.a','ss','Σ','i̇','äpf','更新','😀'):
                for limit in (None,-100,-1,0,1,2,100,2**70,True,.5):
                    run(provider.search_symbols,q,limit,'US')
            run(provider.search_symbols,None,3,'CN')
            run(provider.search_symbols,None,3,'US')
            run(provider.names,['US.A','US.BRK.B','US.DEL','US.A'])
            clock.now.return_value=datetime(2024,12,1,tzinfo=module.ET)
            replies['/v2/assets']=[{'symbol':'B','name':'重载'}]
            run(provider.names,['US.A','US.B'])
            clock.now.return_value=datetime(2024,12,2,tzinfo=module.ET)
            for broken in ({'symbol':None,'name':'bad'},{'name':'bad'},{'symbol':3,'name':'bad'}):
                replies['/v2/assets']=[broken];run(provider.names,['US.A'])
            for a,b in [(date(2024,11,28),date(2024,11,30)),(date(2024,12,1),date(2024,11,29)),
                        (date(2024,11,26),date(2024,11,29)),(date(2024,11,29),date(2025,1,1))]:
                run(provider.trading_days_between,'US.BRK.B',a,b)
            for broken in ([],[{'open':'09:30'}],[dict(calendar[0],open='y')],[dict(calendar[0],date='x')]):
                replies['/v2/calendar']=broken
                run(provider.trading_days_between,'US.A',date(2020,1,1),date(2020,1,2))
            run(provider.watchlists)
            for invalid in ({'id':'bad'}, {'id':None},{'id':key},{'name':'oops'}):
                replies['/v2/watchlists']=[invalid]
                run(provider.watchlists)
            for symbol in ('us.A','US.','US.ABCDEFGHIJKL','US.ABCDEFGHIJKLM','US.A.1','US.ß','US.A\ud800',None,4):
                run(module.ticker,symbol)
        return results

    def test_history_request_validation_and_windows(self):
        old=importlib.import_module(legacy().__package__+'.alpaca_data')
        def replay(module):
            adapter=module.AlpacaData('fixture','fixture')
            calls=[]
            def sessions(start,end):
                calls.append(('calendar',start,end))
                return {}
            def bars(*args):
                calls.append(('bars',*args))
                return []
            adapter._sessions=sessions
            adapter._bars=bars
            results=[]
            with patch.object(module,'datetime',wraps=datetime) as clock:
                clock.now.return_value=datetime(2024,11,30,12,34,56,tzinfo=module.ET)
                for symbol,period,mode,basis in [
                    ('US.A','1x','regular','none'),('US.A','1m','bad','qfq'),('US.A','1m','all','none'),
                    ('HK.00001','1d','all','bad'),('US.A','1d','extended','qfq'),('US.A','1mo','all','qfq'),
                    ('US.A','1m','regular',[]),('US.A',[],'all','none'),('US.A','5m',None,'bad'),
                    ('US.A','1w','regular','qfq'),('US.A','120m','extended','none'),('US.A','1mo','regular','qfq')]:
                    for days,day in [(0,None),(1,date(2024,11,29)),(-1,None),(0,date(2025,11,1))]:
                        calls.clear()
                        try:
                            result=adapter.fetch_bars((symbol,period,mode),days,day,basis)
                        except Exception as e:
                            result=(type(e).__name__,str(e))
                        results.append((result,calls[:]))
            return results
        for i,(a,b) in enumerate(zip(replay(old),replay(alpaca_data),strict=True)):
            with self.subTest(i=i):self.assertEqual(a,b)

    def test_directory_calendar_watchlists_and_errors(self):
        old=importlib.import_module(legacy().__package__+'.alpaca_data')
        for i,(expected,actual) in enumerate(zip(self.replay(old),self.replay(alpaca_data),strict=True)):
            with self.subTest(i=i):self.assertEqual(expected,actual)
