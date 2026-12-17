"""Check submission fingerprints and the exact audit records for old and current workspaces."""
from contextlib import closing, contextmanager
from copy import deepcopy
import importlib
import json
import sqlite3
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_audit, scan_service
from test_order_preview_parity import legacy


class ScanSnapshotParity(unittest.TestCase):
    def test_scope_plan_summary_and_hash(self):
        prefix=legacy().__package__
        old_audit=importlib.import_module(prefix+'.scan_audit')
        old_service=importlib.import_module(prefix+'.scan_service')
        @contextmanager
        def database():
            yield db
        with closing(sqlite3.connect(':memory:')) as db, patch.object(old_audit,'FORMULA_REVISION',scan_audit.FORMULA_REVISION), patch('time.time',return_value=1700000999.25):
            db.execute('CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT)')
            host=SimpleNamespace(connect_db=database, market_data=SimpleNamespace(identity='fixture/前复权'))
            v1=old_service.ScanService(host,None)
            v2=scan_service.ScanService(host,None)
            stock={'id':'radar-favorites','name':'收藏🙂','symbols':['US.BRK-B','SH.600000','US.BRK-B']}
            blank={'id':'empty','name':'空组','symbols':[]}
            groups={'groups':[blank, stock]}
            modern={'markets':{'CN':groups,'US':{'groups':[stock,blank,dict(stock,id='foreign:radar-favorites')]}}}
            cases=0
            for workspace in [{},groups,modern]:
                db.execute("INSERT OR REPLACE INTO settings VALUES('workspace',?)",(json.dumps(workspace),))
                for market in [None,'US','CN']:
                    for kind in ['all','favorites','groups','symbols','members','boards']:
                        scope={'kind':kind,'symbols':['US.BRK-B','US.BRK-B','沪深'], 'groups':['US:empty','US:missing','US:missing','CN:radar-favorites'], 'selection':{'hint':2}}
                        if market: scope['market']=market
                        for frozen in [None,{'targets':None},{'targets':[{'groups':['己','甲','己']},{}]},
                                       {'targets':[],'scope_snapshot':{'captured_at':1,'x':[None]}}]:
                            args=scope,workspace,frozen
                            expected=old_audit.scope_snapshot(*args)
                            actual=scan_audit.scope_snapshot(*args)
                            self.assertEqual(json.dumps(actual),json.dumps(expected))
                            if 'kind' in actual:
                                self.assertEqual(scan_audit.scope_summary(actual),old_audit.scope_summary(expected))
                            if frozen and 'scope_snapshot' in frozen:
                                actual['x'].append(2)
                                self.assertEqual(frozen['scope_snapshot']['x'],[None])
                        for name,line in [('MACD','顶部钝化'),('CHIEF_RESONANCE','main'),('SMA','main')]:
                            plan={'name':'显示名','periods':['1d','5m','1d'],'scope':scope,'rules':[
                                {'name':'只供显示','left':{'name':name,'line':line,'params':{'period':11}},
                                 'op':'gt','right':{'name':'NUMBER','value':1.2345678901234567}},
                                {'op':'lt','period':'15m','temporal':'any','left':{'name':'PRICE'},'right':{'name':'NUMBER','value':2**80}}]}
                            original=deepcopy(plan)
                            expected=old_audit.execution_plan(plan)
                            actual=scan_audit.execution_plan(plan)
                            self.assertEqual(json.dumps(actual),json.dumps(expected))
                            self.assertEqual(scan_service.ScanService.timing_version(plan),old_service.ScanService.timing_version(plan))
                            for kw in [{},{'legacy_timing':True},{'version':1},{'version':None},{'version':9}]:
                                self.assertEqual(v2.fingerprint(plan,**kw),v1.fingerprint(plan,**kw))
                                cases+=1
                            job={'id':'j','plan':plan,'failures':[{},{}],'results':[{}],'plan_name':'过期',
                                 'scope_snapshot':expected,'audit_version':1,'custom':{'empty':None}}
                            self.assertEqual(json.dumps(scan_audit.job_summary(job)),json.dumps(old_audit.job_summary(job)))
                            self.assertEqual(original,plan)
            self.assertEqual(cases,810)
