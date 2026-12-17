"""Compare every shared TongdaXin plan to V1, including its numeric JSON types."""
import importlib
import json
import math
import unittest

from app import tdx_indicators as current
from test_order_preview_parity import legacy


class TdxGraphParity(unittest.TestCase):
    def test_catalog_evaluated_in_rust(self):
        old=importlib.import_module(legacy().__package__+'.tdx_indicators')
        graph=current._graph
        if graph is None:
            self.skipTest('requires the native TongdaXin graph')
        for name,spec in current.SPEC['indicators'].items():
            if name == 'SUPER_CHIEF':  # Added in V2
                continue
            period=spec.get('period','1d')
            slots={'60m':[37800,41400,50400,54000], '120m':[41400,54000]}.get(period,[54000])
            for size in (0,1,2,47,257):
                for style in ('flat','mixed','gaps'):
                    bars=[]
                    for i in range(size):
                        c=1 if style=='flat' else 100+math.sin(i*.47)*17-i*.03
                        session=i//len(slots)
                        volume=None if style=='gaps' and i%23==5 and name!='FULAI' else i%9*197
                        turnover=volume*c if volume is not None and i%5 else None
                        bars.append(dict(time=1735689600-28800+(session//5*7+session%5)*86400+slots[i%len(slots)],
                                         symbol='SH.600000',period=period,open=c if style=='flat' else c-.4,
                                         high=c if style=='flat' else c+.7, low=c if style=='flat' else c-.9,
                                         close=c,volume=volume,turnover=turnover,
                                         fields=dict(chip_winner_95=(i%11)/10,chip_cost_85=c*(1+.05*math.sin(i/7)))))
                    with self.subTest(name=name,size=size,style=style):
                        native=graph.calculate(current._PROGRAMS[name],bars,current.sys.version_info >= (3,12))
                        self.assertIsNotNone(native)
                        got=current.calculate_tdx(bars,name)
                        expected=old.calculate_tdx(bars,name)
                        self.assertEqual(list(got),list(expected))
                        for key in got:
                            for i,(a,b) in enumerate(zip(got[key],expected[key],strict=True)):
                                self.assertEqual((type(a),json.dumps(a)),(type(b),json.dumps(b)),(key,i))

    def test_arbitrary_graph_types_sessions_and_errors(self):
        old = importlib.import_module(legacy().__package__+'.tdx_indicators')
        def observe(func, *args):
            try:
                value = func(*args)
            except Exception as exc:
                return (type(exc).__name__, str(exc))
            return ('value', json.dumps(value, ensure_ascii=False))
        operations = [
            ('ma',['volume',2]),('sum',['volume',2]),('hhv',['high',2]),('llv',['low',2]),
            ('smooth',['close',.3]),('dma',['close','open']),('ref',['close',2]),('filter',['close',2]),
            ('latch',['volume','open']),('barscount',[]),('cn_volume',[]),('date_gate',[]),
            ('available',['volume']),('if',['open','high','low']),('cross',['open','close']),
            ('abs',['close']),('ceil',['close']),('not',['close']),
            ('session_volume_ratio',['volume',2]),('session_volume_ratio',['volume',2,36000,39600]),
            *[(op,['close','open']) for op in ('add','sub','mul','div','mod','max','min','gt','ge','lt','le','eq','and','or')],
        ]
        for style in ('ordinary','gaps','big','noise','missing','wrong_type'):
            bars=[]
            for i in range(9):
                close=[2,0,-1,3.25,1,2.5,0,5,1][i]
                bar=dict(close=close,open=i%2,high=4,low=-3,volume=i+1,symbol='SH.6１２３４５',
                         time=i//2*86400+7200+i%2*3600,turnover=0 if i%2 else 84)
                if style=='gaps' and i%3:bar.update(close=None,volume=None,time=None)
                if style=='big':bar.update(close=10**37+int(close),volume=10**35+i)
                if style=='noise' and i==4:bar.update(open=math.nan,volume=math.inf,turnover=True)
                if style=='missing' and i==5:del bar['open']
                if style=='wrong_type' and i==3:bar['close']='quote'
                bars.append(bar)
            for op,args in operations+[('unsupported',['close']),('add',['unavailable','open'])]:
                nodes=[['first',op,args],['last','available',['first']]]
                with self.subTest(style=style,op=op,args=args):
                    self.assertEqual(observe(current.evaluate_graph,tuple(bars),nodes),observe(old.evaluate_graph,tuple(bars),nodes))
        rows=[dict(open=2,high=3,low=1,close=2,volume=10,time=0,symbol='SH.6１２３４５',period='1d')]*15
        for name in [*current.NAMES,'unknown']:
            for bars in (tuple(rows),rows,[{**r,'period':'2m'} for r in rows]):
                if name=='SUPER_CHIEF':
                    value=current.calculate_tdx(bars,name)
                    self.assertIsNone(old.calculate_tdx(bars,name))
                    self.assertIn('快线',value)
                    self.assertTrue(all(len(line)==len(bars) for line in value.values()))
                else:
                    self.assertEqual(observe(current.calculate_tdx,bars,name),observe(old.calculate_tdx,bars,name),name)

        malformed = [
            [[]], [['out','abs']], [['out','abs',[],None]],
            *[[['out',op,args]] for op in ('dma','latch','smooth','available','filter')
              for args in ([],['volume'],['open','close','volume'])],
        ]
        for count in (0,1,2):
            for nodes in malformed:
                with self.subTest(count=count,nodes=nodes):
                    self.assertEqual(observe(current.evaluate_graph,rows[:count],nodes),
                                     observe(old.evaluate_graph,rows[:count],nodes))
