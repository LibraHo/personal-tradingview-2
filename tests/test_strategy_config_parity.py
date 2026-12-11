"""Compare saved strategy config, validation diagnostics and input immutability to V1."""
from copy import deepcopy
import importlib.util
import os
from pathlib import Path
import unittest

from app.strategy_rules import validate_strategy
from test_strategies import config


def outcome(fn, raw):
    try:
        result = fn(raw)
        return 'ok', repr(result)
    except Exception as exc:
        return type(exc).__name__, str(exc)


class StrategyConfigTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            raise unittest.SkipTest('requires fixed V1 strategy validator')
        spec = importlib.util.spec_from_file_location('app._prior_strategy_rules', Path(root, 'app/strategy_rules.py'))
        cls.old = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.old)

    def compare(self, raw):
        before = repr(raw)
        new = outcome(validate_strategy, raw)
        self.assertEqual(before, repr(raw))
        self.assertEqual(new, outcome(self.old.validate_strategy, raw), repr(raw)[:200])

    def test_normalized_forms_and_invalid_configs(self):
        self.compare(config())
        for raw in (None, [], {}, {'name':'啊'*9000}):
            self.compare(raw)
        fields = {
            ('name',): [None, False, ' ', '轻' * 50, '轻' * 51],
            ('symbol',): ['US.BRK.B','US.A12345678901','US.A123456789012','US.A-B','HK.00700',{},7],
            ('period',): ['1m','60m','120m',[],{}],
            ('mode',): ['regular','extended','all',None,{},[]],
            ('sources',): [[], [None], [{}], [dict(id='a',name='SMA')]*9],
            ('sources',0,'id'): ['', '0a','a__3','A'*25,'A'*26,'slow',[],None],
            ('sources',0,'name'): ['MACD','BBI','PYTHON','EMA','missing',[],None],
            ('sources',0,'params'): [dict(periods=a) for a in ([],['1'],[1,2.5],[1,500],[1]*9)] +
                                     [dict(reset=a) for a in ('session','never','yesterday',[])],
            ('buy',): [[], {'join':[]},{'join':'unknown'},{}],
            ('buy','conditions'): [None,{},[{}]*9,[None]],
            ('buy','conditions',0,'left'): ['close','volume','unknown:main',True,[], 'fast:', 'fast:a:b'],
            ('buy','conditions',0,'op'): ['cross_above','eq',[],{},None,'unknown'],
            ('buy','conditions',0,'right'): ['low','slow:信号',None,True,1e12,1e12+1,-1e12,10**400],
            ('cross_session',): [True,False,0,'false',None],
            ('execution',): [None,[],{},dict(protection={'type':'invalid'})],
            ('execution','session'): ['RTH','ETH','OVERNIGHT','ALL','unknown',[]],
            ('execution','flat_only'): [False,0,None],
        }
        numbers=[False,None,0,.01,1,1.5,2,5,10,100,500,501,100000,100001,float('nan'),float('inf'),10**400]
        for field in ('qty','sell_percent','offset_percent','max_deviation','max_executions'):
            fields['execution',field] = numbers
        for field in ('period','fast','slow','signal','stddev','multiplier'):
            fields['sources',0,'params',field] = numbers
        for path, choices in fields.items():
            for value in choices:
                original = config()
                target = original
                for part in path[:-1]:
                    target = target[part]
                target[path[-1]]=deepcopy(value)
                self.compare(original)
        for source in ('result = {"买入": C - EMA(C, 2)}', '', 'result = C'):
            for params in ({}, {'inputs':[]}, {'inputs':{'value':1}}):
                raw=config()
                raw['sources'][0].update(name='PYTHON',params={'code':source,**params})
                self.compare(raw)
