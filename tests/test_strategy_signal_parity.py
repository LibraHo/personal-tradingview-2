"""Replay completed candles, both signal groups, and indicator evidence against V1."""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest


def replay():
    from app.strategy_rules import evaluate
    from test_strategies import bars, config
    cases = {}
    def check(label, rows, buy, sell=(), *, now=20000, cross=False, join='all', line=None):
        cfg = config()
        cfg.update(cross_session=cross, buy={'join':join, 'conditions':buy},
                   sell={'conditions':list(sell)})
        calls = []
        if line is not None:
            cfg['sources'].append({'id':'custom', 'name':'PYTHON', 'params':{'code':'test'}})
        def runner(code, closed, inputs):
            calls.append([row['time'] for row in closed])
            return {'values':{'test':line}}
        try:
            result = evaluate(cfg, rows, now, python_runner=runner)
        except (ValueError, KeyError, TypeError, IndexError) as exc:
            result = [type(exc).__name__, str(exc)]
        cases[label] = [result, calls]
    def rule(op, right, left='close'):
        return {'op':op,'left':left,'right':right}
    for op in ('gt','gte','lt','lte','eq','cross_above','cross_below'):
        for values in ([3,2,4], [3,2,2], [3,2,1]):
            check(f'{op}-{values}', bars(values), [rule(op, 2)], [rule(op,'fast:main')])
    for label in ('start','end',None):
        rows = bars([3,2,4])
        if label:
            for row in rows:
                row['bar_label'] = label
        close = rows[-1]['time'] + (0 if label == 'end' else 300)
        for offset in (-300,2.999,3,4):
            check(f'closed-{label}-{offset}', rows, [rule('cross_above',2)], now=close+offset)
    check('too-few', bars([4]), [rule('gt',1)])
    rows = bars([3,2,4])
    rows[-1]['session_date'] = 'another session'
    for cross in (False,True):
        check(f'boundary-{cross}', rows, [rule('cross_above',2)], cross=cross)
    for join in ('any','all'):
        check(join,rows,[rule('gt',1),rule('lt','low'),rule('eq','volume')],join=join)
        check(join+'-late-error',rows,[rule('gt',1),rule('eq','fast:absent')],join=join)
    check('empty',rows,[],[])
    for line in ([1,None,3],[1,2,None],[1,2,3],[1,float('nan'),-0.0],[]):
        check('custom-'+str(line),rows,[rule('cross_above',2,'custom:test')],line=line,cross=True)
    for delta in (-1,0,1):
        check('precision-'+str(delta),rows,[rule('gt',2**53,'custom:test')],
              [rule('eq',2**53,'custom:test')],line=[0,2**53,2**53+delta])
    rows[0]['volume'] = None
    check('missing-volume',rows,[rule('gt',1),rule('eq','volume')],join='any')
    return cases


class StrategySignalParity(unittest.TestCase):
    def test_frozen_candle_replay(self):
        reference = os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:
            self.skipTest('requires frozen V1 strategy rules')
        root = Path(__file__).resolve().parents[1]
        def run(directory, use_rust):
            env = dict(os.environ, NAS_MARKET_RUST_STRATEGIES=str(use_rust),
                       MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled',
                       PYTHONPATH=os.pathsep.join((str(directory), os.getenv('PYTHONPATH',''))))
            return subprocess.check_output([sys.executable, str(Path(__file__).resolve())], cwd=directory, env=env)
        old = json.loads(run(reference,0))
        new = json.loads(run(root,1))
        self.assertEqual(old.keys(),new.keys())
        for key in old:
            with self.subTest(key=key):
                self.assertEqual(json.dumps(new[key]), json.dumps(old[key]))
        self.assertTrue(new['boundary-True'][0]['buy'])
        self.assertFalse(new['boundary-False'][0]['buy'])
        self.assertEqual(len(new['custom-[1, 2, 3]'][1]),1)


if __name__ == '__main__':
    print(json.dumps(replay()))
