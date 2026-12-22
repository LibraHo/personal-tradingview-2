"""Compare authored scanner plans, indicator history and scaled output with frozen V1."""
import copy
import importlib.util
import math
import os
from pathlib import Path
import unittest
from app import scan_engine as engine


class OperandReplay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root: raise unittest.SkipTest('requires frozen scanner')
        spec=importlib.util.spec_from_file_location('app._frozen_scan_engine',Path(root)/'app/scan_engine.py')
        cls.old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.old)

    def same(self,fn,*args):
        def call(module):
            try:return getattr(module,fn)(*copy.deepcopy(args))
            except Exception as error:return (type(error).__name__,str(error))
        a,b=call(self.old),call(engine)
        self.assertEqual(a,b,(fn,args[-1],a,b))
        return b

    def test_catalog_validation_warmup_and_offsets(self):
        # V1 predates the Chan scanner. Keep its exact catalog/order and check
        # the additional V2 lines and warm-up independently.
        expected = list(self.old.LINES.items())
        codes = ['B1','B2','B2S','B3','S1','S2','S2S','S3']
        expected.insert(2, ('CHANLUN', codes + [code+'_LOCKED' for code in codes] + ['DIV_TOP_LOCKED', 'DIV_BOTTOM_LOCKED', 'TREND_TOP_LOCKED', 'TREND_BOTTOM_LOCKED', 'RANGE_TOP_LOCKED', 'RANGE_BOTTOM_LOCKED']))
        self.assertEqual(list(engine.LINES.items()), expected)
        self.assertEqual(list(engine.DEFAULT_PERIODS.items()), list(self.old.DEFAULT_PERIODS.items()))
        self.assertEqual(engine.GRAPH_HISTORY,self.old.GRAPH_HISTORY)
        bar=dict(name='PRICE',line='close')
        simple=dict(left=bar,right={'name':'NUMBER','value':1},op='gt')
        base=dict(periods=['5m'],rules=[simple])
        for name,lines in engine.LINES.items():
            for line in lines or [None]:
                for offset in (0,1,250):
                    left=dict(name=name,line=line,offset=offset,value=5)
                    rule={**simple,'left':left,'temporal':'count','window':18,'min_count':3}
                    if name == 'CHANLUN':
                        engine.validate_plan({**base,'rules':[rule]})
                        self.assertEqual(engine.operand_history(left),80+offset)
                        self.assertEqual(engine.rule_history(rule),80+offset+17)
                        continue
                    self.same('validate_plan',{**base,'rules':[rule]})
                    self.same('operand_history',left)
                    self.same('rule_history',rule)
        for field,values in dict(scope=[{'market':'HK'},[],{'market':True}],lookback=[0,51,True,1.0,2**80],
            periods=[None,[],[{}],['1M']],join=['or',None],rules=[[],[3]]).items():
            for v in values:self.same('validate_plan',{**base,field:v})
        for field,values in dict(op=[None,'NE',[]],period=['1Y',{}],max_count=[True,251,-1],temporal=[None,'x',[]],
                left=[None,{'name':[]},{'name':'PRICE','line':'v'}]).items():
            for v in values:self.same('validate_plan',{**base,'rules':[{**simple,field:v}]})
        for field,values in dict(params=[{'stddev':1.75},{'foo':1.75},{'stddev':False},{'slow':math.inf},{'x':2**2048},[]],
                offset=[-.5,True,251],scale=[True,-1e5,1e5+.1,{},2**2048]).items():
            for v in values:self.same('validate_plan',{**base,'rules':[{**simple,'left':{**bar,field:v}}]})

    def test_price_constant_indicator_numeric_types_and_gaps(self):
        rows=[dict(time=i,open=21,close=20+i%8,high=38,low=15,volume=i+7) for i in range(140)]
        for name,line in [('PRICE','close'),('PRICE','volume'),('NUMBER',None),('SMA','main'),('TRIX','signal'),
                ('MACD','hist'),('MACD',engine.STRUCTURE_LINES[0]),('MACD',engine.DIVERGENCE_LINES[0]),
                ('SIXPULSE','REDS'),('SIXPULSE','GREENS'),('DMI','adx')]:
            for scale in [-1.,1,1.,.005,True]:
                for lag in (0,3,250):
                    o=dict(name=name,line=line,scale=scale,offset=lag,value=2**65+1)
                    actual=self.same('series',rows,o)
                    expected=self.old.series(rows,o)
                    self.assertEqual([type(v) for v in actual],[type(v) for v in expected])
        for value in (True,-0.,2**2048,float('nan'),float('inf')):
            for scale in (1,-1,1.0):self.same('series',rows,dict(name='NUMBER',value=value,scale=scale))
