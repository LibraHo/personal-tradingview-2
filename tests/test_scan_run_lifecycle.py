"""Compare persisted job transitions at the public execution entry with frozen V1."""
import asyncio
from copy import deepcopy
import importlib.util
import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from app import scan_service


class ScanLifecycleParity(unittest.IsolatedAsyncioTestCase):
    async def test_start_terminal_and_concurrent_control_on_interrupt(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:
            self.skipTest('requires frozen scan service')
        spec=importlib.util.spec_from_file_location('app._frozen_scan_lifecycle',Path(root)/'app/scan_service.py')
        reference=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(reference)

        async def run(module, feed, timing, done, started, interruption, control):
            model={'id':'job','market_feed':feed,'plan':{'rules':[],'periods':['1m']},'done':done,
                   'timing_version':timing,'started':started,'status':'queued','results':[],'failures':[]}
            transitions=[]
            def store(table, job):
                model.update(deepcopy(job))
                transitions.append(('write',deepcopy(job)))
            def halt(job):
                transitions.append(('halt',job['status']))
                return False
            async def resolve(*args,**kwargs):
                if interruption:
                    model['status']=control
                    raise interruption()
                return []
            service=SimpleNamespace(serial=asyncio.Lock(),native_database=None,resolve=resolve,
                                    get=lambda table,key:deepcopy(model),put=store,halt_requested=halt,
                                    timing_version=lambda plan:2,fingerprint=lambda plan:'changed',feed_identity=lambda:'fixture')
            with patch.object(module.time,'time',return_value=7.5):
                try:
                    await module.ScanService.execute(service,{'id':'job','status':'queued'},None,None)
                except asyncio.CancelledError:
                    transitions.append(('cancelled',))
            return transitions,model

        cases=[(feed,version,done,start,None,'') for feed in ('fixture','previous') for version in (1,2)
               for done in (0,1) for start in (None,3.5)]
        cases.extend(('fixture',2,0,None,exc,state) for exc in (asyncio.CancelledError,ValueError)
                     for state in ('queued','paused','cancelled','pausing','cancelling','running','failed'))
        for case in cases:
            with self.subTest(case=case):
                old=await run(reference,*case)
                self.assertEqual(await run(scan_service,*case),old)
