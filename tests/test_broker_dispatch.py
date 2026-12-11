"""Replay trading RPC deadlines and cancellation through the trade application's normal endpoints."""
import asyncio
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Event
from types import SimpleNamespace
import unittest
from unittest.mock import patch


async def replay(root):
    from fastapi import HTTPException
    from app.trade_api import create_app
    from app.trading import TradeError

    output=[]
    request=SimpleNamespace(state=SimpleNamespace(owner='fixture-session'))
    body=SimpleNamespace(preview_id='fixture-preview',operation_id='fixture-operation')
    for active in (False,True):
        app=create_app(root/str(active),SimpleNamespace(source_id='fixture',capabilities=['trading'] if active else ['archive']))
        routes={r.path:r.endpoint for r in app.routes if hasattr(r,'endpoint')}
        calls=[]
        engine=app.state.engine
        def echo(method):
            def invoke(*args):
                calls.append([method,*args])
                return {'method':method}
            return invoke
        for method in ('accounts','state','quote','commit','preferences','lock'):
            setattr(engine,method,echo(method))
        async def call(path,*args):
            try:
                return await routes['/api/trade/'+path](*args)
            except HTTPException as error:
                return [error.status_code,error.detail]

        async with app.router.lifespan_context(app):
            for restart in (False,True):
                app.state.opend_restarting=restart
                for path,args in [('state',(request,)),('accounts',()),('quote',('US.FIXTURE',)),('commit',(body,request))]:
                    output.append([active,restart,path,await call(path,*args)])
            if active:
                app.state.opend_restarting=False
                for exc in (TradeError('模拟拒绝'),OSError('private error'),TimeoutError()):
                    def fail(*_):
                        raise exc
                    engine.quote=fail
                    output.append(['exception',await call('quote','US.FIXTURE')])
                wait=asyncio.wait_for
                async def shorter(future,timeout):
                    return await wait(future,.08 if timeout==15 else .04 if timeout==.2 else timeout)
                for abandon in (False,True):
                    entered,release=Event(),Event()
                    def pending(*args):
                        calls.append(['pending',*args]);entered.set()
                        if not release.wait(4):
                            raise AssertionError('loopback worker was never released')
                        raise TradeError('late result')
                    with patch.object(asyncio,'wait_for',shorter):
                        engine.commit=pending
                        operation=asyncio.create_task(call('commit',body,request))
                        try:
                            self_started=await asyncio.to_thread(entered.wait,2)
                            if not self_started:
                                raise AssertionError('worker was never called')
                            if abandon:operation.cancel()
                            try:
                                result=await operation
                            except asyncio.CancelledError:
                                result='caller cancelled'
                            output.append(['pending',abandon,result,await call('accounts')])
                        finally:release.set()
                        output.append(['after release',await call('accounts')])
            output.append(['calls',list(calls)])
    return output


class BrokerDispatchContract(unittest.TestCase):
    def test_simulated_broker_runs_one_operation_after_timeout_or_cancel(self):
        root=Path(__file__).resolve().parents[1]
        reference=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not reference:self.skipTest('requires frozen V1 service')
        def run(source):
            with tempfile.TemporaryDirectory() as folder:
                env=dict(os.environ,PYTHONPATH=str(source),TRADING_DATA_DIR=folder,BROKER_PROVIDER='disabled',
                         MARKET_DATA_PROVIDER='disabled')
                data=subprocess.check_output([sys.executable,str(Path(__file__).resolve()),folder],env=env,cwd=source)
            return json.loads(data)
        old,new=run(reference),run(root)
        self.assertEqual(old,new)
        pending=[row for row in new if row[0]=='pending']
        self.assertEqual([r[3][0] for r in pending],[503,503])
        self.assertEqual([r[2] if r[1] else r[2][0] for r in pending],[504,'caller cancelled'])
        calls=new[-1][1]
        self.assertEqual(sum(c[0]=='pending' for c in calls),2)


if __name__=='__main__':
    print(json.dumps(asyncio.run(replay(Path(sys.argv[1])))))
