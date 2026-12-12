"""Replay strategy command routes against a private fixture with a fake account grant."""
from contextlib import ExitStack
from copy import deepcopy
from importlib.util import spec_from_file_location, module_from_spec
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch
import os
import unittest

from fastapi import FastAPI, HTTPException
from fastapi.testclient import TestClient
from app import strategy_api


def replay(module):
    app=FastAPI()
    @app.middleware('http')
    async def owner(request,call_next):
        request.state.owner='test-browser'
        return await call_next(request)

    history=[]
    case={}
    store=Mock()
    def row(sid):
        history.append(('get',sid))
        if sid!='x':raise ValueError('策略不存在')
        return {'id':sid,'revision':case.get('revision',1),'config':{'execution':{'session':case.get('session','RTH')}},
                'enabled':case.get('enabled',True)}
    def record(name,value):
        def perform(*args):
            history.append((name,*args))
            if case.get('failed')==name:raise ValueError(name+' failed')
            return deepcopy(value)
        return perform
    store.get.side_effect=row
    for name,value in [('start',{'started':True}),('arm',None),('disarm',None),('list',[{'id':'x'}]),('save',{'id':'x'}),
                       ('delete',None),('events',[]),('event',None)]:
        getattr(store,name).side_effect=record(name,value)
    def validate(body):
        if not body.get('valid'):
            raise SyntaxError('fixture config')
        return {'cfg':body.get('id')}
    async def evaluate(cfg,lease=False):
        history.append(('evaluate',cfg,lease))
        if case.get('changed'):case['revision']=2
        if case.get('restart_after'):app.state.opend_restarting=True
        if case.get('failed')=='evaluate':raise ValueError('fixture offline')
        return {'stale':case.get('stale',False),'bar_time':123}
    async def rpc(method,who,account,env):
        assert method=='strategy_authorize'
        history.append((method,who,account,env))
        if case.get('failed')=='rpc':raise HTTPException(403,'fixture denied')
        if case.get('changed'):case['revision']=2
        return {'expires':case.get('expires',2048)}

    outcomes=[]
    with ExitStack() as patches:
        patches.enter_context(patch.object(module,'market_evaluate',evaluate))
        patches.enter_context(patch.object(module,'StrategyStore',return_value=store))
        patches.enter_context(patch.object(module,'validate_strategy',validate))
        patches.enter_context(patch.object(module,'time',SimpleNamespace(time=lambda:1000)))
        module.register_strategy_api(app,Path('/unused'),None,rpc)
        client=patches.enter_context(TestClient(app))
        payload={'id':'x','acc_id':17,'confirm':'ARM STRATEGY','env':'SIMULATE','enabled':True,'valid':True}
        def run(path,changes=None,body=None):
            case.clear()
            case.update(changes or {})
            history.clear()
            app.state.opend_restarting=case.get('restarting',False)
            url='/api/trade/strategies'+path
            response=client.get(url) if path=='' or path.startswith('/events') else client.post(url,json={**payload,**(body or {})})
            outcomes.append((response.status_code,response.json(),deepcopy(history)))
        for path in ['', '/events', '/events?id=x','/events?id=no','/disarm','/delete','/save','/test','/start','/arm']:
            run(path)
            if path not in ('','/events','/events?id=x','/events?id=no'):
                run(path,body={'id':'missing'})
        for path in ('/test','/save'):
            run(path,body={'valid':False});run(path,{'failed':'evaluate' if path=='/test' else 'save'})
        for flag in ({'stale':True},{'restarting':True},{'restart_after':True},{'changed':True},{'failed':'start'},
                     {'failed':'evaluate'},{'failed':'event'}):run('/start',flag)
        for enabled in (False,1,'true',None):run('/start',body={'enabled':enabled})
        for edits in ({'env':None},{'env':'bad'},{'confirm':'no'},{'acc_id':None}):run('/arm',body=edits)
        for flag in ({'session':'ETH'},{'enabled':False},{'failed':'rpc'},{'changed':True},{'expires':1210},
                     {'expires':1600},{'failed':'arm'}):run('/arm',flag)
    return outcomes


class StrategyCommandParity(unittest.TestCase):
    def test_admission_audit_and_revision_revalidation(self):
        directory=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not directory:self.skipTest('requires frozen V1 strategy API')
        spec=spec_from_file_location('app._frozen_strategy_commands',Path(directory)/'app/strategy_api.py')
        old=module_from_spec(spec);spec.loader.exec_module(old)
        expected=replay(old)
        actual=replay(strategy_api)
        for index,(a,b) in enumerate(zip(expected,actual,strict=True)):
            self.assertEqual(a,b,index)
