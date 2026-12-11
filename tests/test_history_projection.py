"""Direct and HTTP-format cache reads keep V1 provider provenance, session labels and SQLite extensions."""
import ast
from datetime import datetime
from hashlib import sha256
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from app import main


def fixture_metadata(market, live=False):
    return SimpleNamespace(provider=SimpleNamespace(source_id='quotes' if live else 'hist'),
                           time_label=lambda symbol,period:'end' if live else 'start')


def v1_decoder():
    root=os.getenv('NAS_MARKET_V1_REFERENCE')
    if not root:
        return None
    source=(Path(root)/'app/main.py').read_text()
    parts=[ast.get_source_segment(source,n) for n in ast.parse(source).body
           if getattr(n,'name',None) in ('row_to_bar','session_fields')]
    namespace=dict(vars(main), market_data=SimpleNamespace(for_market=fixture_metadata))
    exec('\n'.join(parts),namespace)
    return namespace['row_to_bar']


class HistoryProjection(unittest.TestCase):
    def setUp(self):
        temp=self.enterContext(TemporaryDirectory())
        self.enterContext(patch.object(main,'DB',str(Path(temp)/'bars.db')))
        self.enterContext(patch.object(main,'scope_for',return_value='hist~quotes/none/stable'))
        self.enterContext(patch.object(main.market_data,'for_market',side_effect=fixture_metadata))
        main.init_db()
        self.decode=v1_decoder()

    def test_legacy_columns_dst_and_provider_labels(self):
        digest=sha256()
        with main.connect_db() as db:
            for name in ('marker','provider','bar_label','fields'):
                db.execute('ALTER TABLE bars ADD COLUMN '+name)
            for symbol,zone in [('SH.600000',main.CN_TZ),('US.AAPL',main.ET)]:
                for period in ('5m','240m','1d','1w','1mo'):
                    for day in ('2026-03-08','2026-11-01','2026-11-27'):
                        for index,clock in enumerate(('00:00','04:00','09:30','11:30','13:00','16:00','20:00')):
                            stamp=int(datetime.fromisoformat(day+'T'+clock).replace(tzinfo=zone).timestamp())
                            for delta,origin in [(0,None),(1,'quotes'),(2,''),(3,'hist')]:
                                extra=json.dumps({'_observed_at':index if delta else None,'custom':'量'} if delta%2 else {})
                                db.execute('INSERT INTO bars(scope,symbol,period,mode,time,origin,extra_fields,marker,provider,bar_label,fields) VALUES(?,?,?,?,?,?,?,?,?,?,?)',
                                     ('hist~quotes/none/stable',symbol,period,'regular',stamp+delta,origin,
                                      extra.encode('utf-16') if delta==1 else extra,'旧字段','quotes' if delta==2 else None,'previous',99))
        for symbol in ('SH.600000','US.AAPL'):
            for period in ('5m','240m','1d','1w','1mo'):
                key=(symbol,period,'regular')
                with main.connect_db() as db:
                    raw=[dict(r) for r in db.execute('SELECT * FROM bars WHERE symbol=? AND period=? ORDER BY time',key[:2])]
                for observe in (True,False):
                    projected=main._read_cached_bars(key,0,through=2**32,include_observation=observe)
                    if self.decode:
                        self.assertEqual(json.dumps(projected),json.dumps([self.decode(r,observe) for r in raw]))
                    with patch.object(main.native_cache,'read_local',None):
                        self.assertEqual(projected,main._read_cached_bars(key,0,through=2**32,include_observation=observe))
                    check=json.dumps(projected,ensure_ascii=False,separators=(',',':')).encode()
                    digest.update(check)
        self.assertEqual(digest.hexdigest(),'cbd085ccb088bd70d454914974e4e702ab1ab691c0d00227aa3d0e5d520cb825')

    def test_float_timestamp_and_invalid_extra(self):
        key=('US.AAPL','5m','regular')
        with main.connect_db() as db:
            db.execute('INSERT INTO bars(scope,symbol,period,mode,time,extra_fields) VALUES(?,?,?,?,?,?)',
                       ('hist~quotes/none/stable',*key,1.25,'{}'))
        result=main._read_cached_bars(key,0,through=3)[0]
        self.assertEqual(result['session'], main.session_fields(1.25,'US.AAPL')[0])
        for invalid,exception in [('[]',TypeError),('[',json.JSONDecodeError),('null',AttributeError)]:
            with main.connect_db() as db:
                db.execute('UPDATE bars SET extra_fields=?',(invalid,))
            with self.assertRaises(exception):
                main._read_cached_bars(key,0,through=3)

    def test_registered_sqlite_values_and_window_bounds(self):
        import sqlite3
        key=('US.BOUNDS','5m','regular')
        scope=main.scope_for(*key[:2])
        with main.connect_db() as db:
            db.executemany('INSERT INTO bars(scope,symbol,period,mode,time,open,high,low,close,volume) VALUES(?,?,?,?,?,?,?,?,?,?)',
                           [(scope,*key,t,1,2,0,1,1) for t in (5,10,15,20)])
        class Parameter:
            def __init__(self,value):self.value=value
            def __conform__(self,protocol):
                return self.value if protocol is sqlite3.PrepareProtocol else None
        for lower,limit,before,end,want in [
            (Parameter(5),2,None,None,[15,20]),(5.25,3,Parameter(20),None,[10,15]),
            (5.25,None,None,Parameter(15),[10,15]),(Parameter(200),4,None,None,[]),
            (5,0,None,None,[]),(5,-1,None,None,[5,10,15,20])]:
            with self.subTest(want=want):
                result=main._read_cached_bars(key,lower,limit,before=before,through=end)
                self.assertEqual([b['time'] for b in result],want)
        for lower,kind in [(object(),sqlite3.ProgrammingError),(2**80,OverflowError)]:
            with self.assertRaises(kind):main._read_cached_bars(key,lower,2)
        with patch.object(main.native_cache,'read_local',side_effect=OSError('temporary reader failure')):
            self.assertEqual([b['time'] for b in main._read_cached_bars(key,5,2)],[15,20])
        with patch.dict(sqlite3.adapters):
            sqlite3.register_adapter(int, lambda value: 15 if value == 5 else value)
            self.assertEqual([b['time'] for b in main._read_cached_bars(key,5,4)],[15,20])
        class Indexable(Parameter):
            def __index__(self): return 0
        self.assertEqual([b['time'] for b in main._read_cached_bars(key,Indexable(15),4)],[15,20])
