import json
import unittest
from unittest.mock import Mock
from app import scan_service


class TimedBars(list):
    pass


@unittest.skipUnless(scan_service._native_batch, 'requires the production Rust scan batch')
class ScanBatchPlanTests(unittest.TestCase):
    def test_resume_retry_order_and_period_errors(self):
        plan = {'periods':['1h','1d'], 'rules':[{'period':'1d'},{'period':'5m'},{'period':''},{'period':'1d'}]}
        batch=scan_service._native_batch(plan,{'US.A':['5m','1d','5m'],'US.C':[]},[{'symbol':'US.A','period':'1d'}])
        self.assertEqual(batch.total([{'symbol':'US.A'},{'symbol':'US.B'},{'symbol':'US.C'}]),5)
        self.assertEqual(batch.work('US.A'),(['5m','5m'],['5m','1d']))
        self.assertEqual(batch.work('US.B'),(['1h','1d'],['1h','1d','5m']))
        self.assertEqual(batch.work('US.C'),([],[]))
        batch.check_inputs('1d',{'2h':'irrelevant'})
        with self.assertRaises(ValueError) as raised:
            batch.check_inputs('5m',{'1h':'ignored','5m':'first','1d':'second'})
        self.assertEqual(str(raised.exception),'5m: first; 1d: second')

    def test_result_evidence_sources_and_expiry(self):
        rows=[{'time':1,'match':True,'checks':[1]},{'time':2,'match':False,'checks':[0]},
              {'time':3,'match':True,'checks':[2]},{'time':4,'match':False,'checks':[]}]
        data={'1d':TimedBars([{'time':2,'provider':'B'},{'time':7,'provider':'A','adjustment':'hfq'}]),
              '1m':[{'time':10,'provider':'C'},{'time':20}]}
        data['1d'].valid_until=180
        for lookback in (0,1,2,10,-2):
            for values in (rows, rows[:1],[]):
                batch=scan_service._native_batch({'periods':['1m'],'rules':[{'period':'1d'}],'lookback':lookback},{},[])
                clock=Mock(return_value=110.25)
                row={'symbol':'US.T','period':'1m'}
                candidates=[v for v in values[-lookback:] if v['match']]
                chosen=(candidates or values)[-1] if values else {'match':False,'valid':False,'checks':[],'note':'所选时段尚无符合时间要求的 K 线'}
                expected={**row,**chosen,'status':'matched' if chosen['match'] else 'unmatched','source':'nas_cache',
                          'bar_providers':['A','B','C'],'adjustment':None,'data_time':20,'detected_at':110.25}
                expiry=batch.project(row,values,data,'1m',clock)
                self.assertEqual(clock.call_count,3)
                self.assertEqual(expiry,120)
                self.assertEqual(json.dumps(row),json.dumps(expected))
