"""OpenD order-book rows and subscription state on synthetic SDK replies."""
import importlib.util
import math
import os
import random
import sys
import unittest
from collections import UserDict
from decimal import Decimal
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from app import depth


class DepthParityTests(unittest.TestCase):
    def reference(self):
        if folder:=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'):
            spec=importlib.util.spec_from_file_location('app._v1_depth',Path(folder)/'app/depth.py')
            module=importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            return module
        self.skipTest('requires frozen order-book adapter')

    def test_book_exchange_clock(self):
        reference = self.reference()
        for value in (None, '', 'N/A', 'bad', '2024-02-30', '2024-03-10 02:30:00',
                      '2024-11-03 01:30:00', '2024-11-03T01:30:00-05:00',
                      '2024-06-14T12:45:00Z', '2024-06-14 12:45:00.234567',
                      '2024-06-14 12:45:00', '2024-06-14 12:45:00+08:00'):
            with self.subTest(value=value):
                self.assertEqual(depth.us_book_timestamp(value), reference.us_book_timestamp(value))

    def test_sdk_rows_numbers_group_order_and_error_contract(self):
        reference=self.reference()
        rng=random.Random(1905)
        items=[(), (None,1), (0,-5), ('0.025','1'), (Decimal('2.675'),1), [True,2], (math.inf,2),
               ('1e308','1e308'), ('19',math.nan), (2**60,3), (-0.,1)]
        for _ in range(24):
            book={key:[rng.choice(items) for _ in range(rng.randrange(10,90))] for key in ('Bid','Ask')}
            expected=reference.levels(book)
            self.assertEqual(depth.levels(book),expected)
        with self.assertRaises(KeyError):
            depth.levels({'Bid':[{}]})

    def test_quota_and_idle_release_match_both_sdk_channels(self):
        reference=self.reference()
        sdk=SimpleNamespace(RET_OK=0,SubType=SimpleNamespace(TICKER='TICKER',ORDER_BOOK='ORDER_BOOK'),
                            Session=SimpleNamespace(ALL='ALL',RTH='RTH'))
        def run(module,subtype,mapping):
            feed=module.DepthFeed(subtype)
            feed.subscriptions=mapping()
            calls=[]
            refusing={'subscribe':False,'unsubscribe':False}
            def subscribe(symbols,channels,**kwargs):
                calls.append(('sub',list(symbols),list(channels),kwargs))
                return (9,'fixture subscribe') if refusing['subscribe'] else (0,'')
            def unsubscribe(symbols,channels):
                calls.append(('unsub',list(symbols),list(channels)))
                return (9,'fixture unsubscribe') if refusing['unsubscribe'] else (0,'')
            ctx=SimpleNamespace(subscribe=subscribe,unsubscribe=unsubscribe,close=lambda:calls.append(('close',)))
            feed.ctx=ctx
            snapshots=[]
            def stage():
                snapshots.append(([(s,list(v)) for s,v in feed.subscriptions.items()],feed.ctx is not None))
            with patch.dict(sys.modules,{'moomoo':sdk}):
                refusing['subscribe']=True
                with self.assertRaisesRegex(ValueError,'fixture subscribe'):
                    feed.subscribe(ctx,'US.TEST',0.,sdk)
                stage()
                refusing['subscribe']=False
                for symbol in ('US.TEST','SH.600000','US.B','US.C'):
                    feed.subscribe(ctx,symbol,1.,sdk)
                with self.assertRaisesRegex(ValueError,'四只'):
                    feed.subscribe(ctx,'US.E',2.,sdk)
                feed.subscribe(ctx,'US.TEST',2.,sdk)
                for clock,refuse in ((65.999,False),(66.,True),(66.,False),(66.999,False),(67.,False)):
                    refusing['unsubscribe']=refuse
                    with patch('time.monotonic',return_value=clock):
                        feed.cleanup()
                    stage()
            return calls,snapshots
        for subtype in ('ORDER_BOOK','TICKER'):
            for mapping in (dict,UserDict):
                expected=run(reference,subtype,mapping)
                actual=run(depth,subtype,mapping)
                self.assertEqual(actual,expected)
                self.assertEqual(actual[1][-1],([],False))

    def test_book_state_and_tick_cache_boundaries_and_errors(self):
        reference=self.reference()
        sdk=SimpleNamespace(RET_OK=0,SubType=SimpleNamespace(TICKER='TICKER',ORDER_BOOK='ORDER_BOOK'),
                            Session=SimpleNamespace(ALL='ALL',RTH='RTH'))
        class Frame:
            def __init__(self,rows):
                self.iloc=rows
            def __len__(self):
                return len(self.iloc)
            def to_dict(self,kind):
                return self.iloc
        def run(module):
            counts=[]
            fail={'book':False,'tick':False}
            def order_book(*args,**kwargs):
                counts.append('book')
                return (1,'rejected') if fail['book'] else (0,{'Bid':[(1,2)],'svr_recv_time_bid':'2026-11-01 01:30:00','svr_recv_time_ask':'N/A'})
            def state(*args):
                counts.append('state')
                return 0,Frame([{'market_state':'OVERNIGHT'}])
            def ticks(*args,**kwargs):
                counts.append('tick')
                return (1,'rejected') if fail['tick'] else (0,Frame([]))
            ctx=SimpleNamespace(subscribe=lambda *a,**kw:(0,''),get_order_book=order_book,
                                get_market_state=state,get_rt_ticker=ticks)
            feed=module.DepthFeed()
            flow=module.DepthFeed('TICKER')
            feed.ctx=flow.ctx=ctx
            result=[]
            with patch.dict(sys.modules,{'moomoo':sdk}),patch('time.time',return_value=1234.25):
                for clock in (0.,math.nextafter(.8,0.),.8,math.nextafter(2.,0.),2.,10.,12.,22.,24.,26.,26.1):
                    with patch('time.monotonic',return_value=clock):
                        fail['book']=fail['tick']=clock==26.
                        for read in (feed.read,flow.read_ticks):
                            try:result.append(read('US.TEST'))
                            except ValueError as e:result.append(str(e))
                        result.append((list(counts),list(feed.cache),list(flow.cache),dict(feed.states)))
            return result
        expected=run(reference)
        self.assertEqual(run(depth),expected)
