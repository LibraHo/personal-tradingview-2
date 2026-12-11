"""Compare scheduling, window validation and terminal monitor states with V1."""
import importlib
import json
import unittest
from app import monitor_sessions, monitor_validity, scan_service
from test_extended_session_parity import old, outcome


class MonitorSettingsParity(unittest.TestCase):
    def setUp(self):
        self.reference=old().__package__

    def test_recurring_scan_schedule(self):
        legacy=importlib.import_module(self.reference+'.scan_service').validate_schedule
        scalar=[None, False, {}, [], 'daily', {'kind':'fixed'}, {'kind':'daily'}]
        base={'kind':'daily','times':['09:00','15:59','09:00']}
        fields={'times':[None,{},'09:00',[],['09:00']*25,['00:00','23:59'],['1２:2۳','00:00'],
                         ['０0:10'],['2２:39'],['15:6０'],['19:4²'],['09:00\n'],[1]],
                'timezone':[{},None,'America/New_York','Asia/Shanghai','UTC','Etc/GMT+8','Not/AZone','/etc/utc'],
                'weekdays':[[True],[0,7],[-1],[],0,[2**70],[6,1,1],list(range(7)),[2.0]],
                'extra':[None,{}]}
        cases=scalar+[base]+[{**base,k:v} for k,values in fields.items() for v in values]
        for schedule in cases:
            self.assertEqual(outcome(scan_service.validate_schedule,schedule),outcome(legacy,schedule),schedule)

    def test_market_windows(self):
        legacy=importlib.import_module(self.reference+'.monitor_sessions').validate_windows
        cases=[None,False,{},[],{'HK':None},{'US':None},{'US':[]},{'CN':[{}]},{'CN':['x']}]
        for market in ['US','CN']:
            for a,b in [('09:30','10:00'),('23:15','03:00'),('11:30','13:00'),('15:00','16:00'),
                        ('13:00','13:00'),('2２:00','01:00'),('0９:3٠','11:30'),('15:00','19:4²')]:
                for zone in [None,'US/Eastern','America/New_York','Asia/Shanghai','default']:
                    for basis in ['omitted',None,'close']:
                        row={'start':a,'end':b}
                        if zone!='default':row['timezone']=zone
                        if basis!='omitted':row['basis']=basis
                        cases.append({market:[row]})
            rows=[{'start':a,'end':b} for a,b in [('09:30','11:30'),('13:00','15:00'),('20:00','02:00'),('02:00','04:00')]]
            for pair in [(a,b) for a in rows for b in rows]:
                cases.append({market:list(pair)})
        cases += [{'US':[{'start':'03:00','end':'06:00','extra':True}]},
                  {'CN':[{'start':'11:30','end':'15:00'}]*9},
                  {'US':[{'start':'05:00','end':'06:00','timezone':'Asia/Shanghai'},
                         {'start':'01:00','end':'04:00'}],'CN':[{'start':'09:30','end':'11:30'}]}]
        for case in cases:
            self.assertEqual(outcome(monitor_sessions.validate_windows,case),outcome(legacy,case),case)

    def test_monitor_validity_and_stop(self):
        prior=importlib.import_module(self.reference+'.monitor_validity')
        cases=[None,{},'once',False,{'mode':'other'},{'mode':'once','x':1},{'mode':'always'},{'mode':'until'}]
        for value in [True,0,-1,1,7,8,9,1.0,'8',2**90,prior.MAX_EXPIRY,prior.MAX_EXPIRY+1]:
            cases.extend([{'mode':'until','expires_at':value},{'mode':'once','expires_at':value}])
        for case in cases:
            for now in [None,7,8]:
                self.assertEqual(outcome(monitor_validity.normalize_validity,case,now),outcome(prior.normalize_validity,case,now))
            for trigger in [None,False,'event']:
                monitor={'validity':case,'triggered_event_id':trigger}
                self.assertEqual(outcome(monitor_validity.validity_status,monitor,8),outcome(prior.validity_status,monitor,8))
        for value in [{},{'enabled':True,'force_run':True,'keep':'保留'},{'next_run':42,'enabled':True}]:
            a,b=value.copy(),value.copy()
            self.assertEqual(prior.stop_monitor(a),monitor_validity.stop_monitor(b))
            self.assertEqual(json.dumps(a),json.dumps(b))
