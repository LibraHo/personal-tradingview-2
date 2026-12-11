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
