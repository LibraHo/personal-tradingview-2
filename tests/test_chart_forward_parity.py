"""Replay the TLS gateway's chart requests against a local, in-memory upstream."""
import asyncio
import importlib
import io
import unittest
import urllib.error
from contextlib import nullcontext
from types import SimpleNamespace
from unittest.mock import patch

from fastapi import FastAPI, HTTPException
from starlette.datastructures import Headers
from app import chart_gateway
from test_order_preview_parity import legacy


class ChartForwardParity(unittest.TestCase):
    async def replay(self, module, requests):
        app = FastAPI()
        module.register_chart_gateway(app,None,'cookie')
        handlers = {r.endpoint.__name__: r.endpoint for r in app.routes}
        observations = []
        for group, method, path, size, code in requests:
            trace = []

            async def read():
                trace.append('body')
                return b'x'*size

            def exchange(req, timeout):
                trace.append((req.full_url, req.method, tuple(sorted(req.header_items())),
                              None if req.data is None else len(req.data), timeout))
                if not code:
                    raise OSError('unavailable')
                if code >= 400:
                    raise urllib.error.HTTPError(req.full_url,code,'error',{},io.BytesIO(b'upstream detail'))
                return nullcontext(SimpleNamespace(status=code,read=lambda: b'upstream ok'))

            headers=Headers({'Authorization':'Bearer fixture','If-Match':'5','Idempotency-Key':'operation',
                             'Cookie':'local-session','Content-Type':'text/plain'})
            request=SimpleNamespace(method=method,headers=headers,url=SimpleNamespace(query='page=2&q=a%20b'),body=read)
            with patch.object(module,'authenticate_drawing',side_effect=lambda _:trace.append('authenticate')),patch('urllib.request.urlopen',exchange):
                try:
                    response=await handlers[group](path,request)
                    result=(response.status_code,response.body,dict(response.headers))
                except HTTPException as error:
                    result=(error.status_code,error.detail)
            observations.append((result,trace))
        return observations

    def test_bound_routes_headers_limits_and_upstream_results(self):
        old = importlib.import_module(legacy().__package__+'.chart_gateway')
        ident='abcd'*8
        objects = ['status','quotes','indicators','opening-range','depth','capital-flow','bars/older','bars',
                   'chart/time-grid','symbols/search','settings/workspace','settings/theme','settings/depth-US.BRK.B',
                   'settings/depth-US.ABCDEFGHIJKLM','scanner/jobs','scanner/push-profiles','scanner/stock-watches',
                   'watchlists/import','radar/heatmap','quote/retry','strategy/evaluate','review/dashboard',
                   'review/export','review/rules','review/rules/rule-1','review/days/2026-12-01','review/weeks/2026-12-7',
                   'unknown']
        for collection in ['watchlists','plans','jobs','monitors','events','health','scope-preview']:
            objects.extend(f'scanner/{collection}/{ident}'+suffix for suffix in ('','/retry','/start','/results','/pause'))
        for noun in ('book','backlinks','broker','opend','autofill','autofill/history','plans','fills','positions',
                     'reconcile','opend/sync','broker/sync','plans/'+ident,'fills/'+ident,'plans/'+ident+'/daily',
                     'plans/'+ident+'/bars','plans/'+ident+'/fills/'+ident,'fills/'+ident+'/review'):
            objects.append('review/ledger/'+noun)
        requests=[('market_proxy',method,path,3,200) for path in objects for method in ['GET','POST','PUT','DELETE']]
        requests+=[('drawing_proxy',method,path,2,201) for path in ['objects','capabilities','visibility','objects/tool-1',
                    'objects/'+'a'*128,'objects/'+'a'*129,'unknown'] for method in ['GET','POST','PATCH','PUT','DELETE']]
        for group,method,path,limit in [('agent_proxy','POST','review/days',524288),('agent_proxy','GET','events',32768),
            ('drawing_proxy','POST','objects',32768),('market_proxy','POST','review/ledger/autofill',524288),
            ('market_proxy','GET','bars',32768),('review_patch_proxy','PATCH','2026-12-01',524288)]:
            requests.extend((group,method,path,size,code) for size in (limit,limit+1) for code in (202,401,404,0))
        requests.append(('review_patch_proxy','PATCH','not-a-date',3,200))
        old_res=asyncio.run(self.replay(old,requests))
        new_res=asyncio.run(self.replay(chart_gateway,requests))
        for req,v1,v2 in zip(requests,old_res,new_res,strict=True):
            with self.subTest(case=req):
                self.assertEqual(v1,v2)

    def test_wire_exchange_and_reply_bytes(self):
        import os
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
        from threading import Thread
        incoming=[]
        class Fixture(BaseHTTPRequestHandler):
            def log_message(self,*args):
                pass
            def do_GET(self):
                incoming.append((self.command,self.path,self.headers.get('Cookie'),self.headers.get('Authorization')))
                if 'redirect' in self.path:
                    self.send_response(302)
                    self.send_header('Location','/api/status?final')
                    self.end_headers()
                    return
                code=401 if 'denied' in self.path else 200
                self.send_response(code)
                self.end_headers()
                self.wfile.write(b'non-json fixture \xff')
            do_POST=do_GET
        async def replay(module):
            app=FastAPI()
            module.register_chart_gateway(app,None,'cookie')
            handlers={r.endpoint.__name__:r.endpoint for r in app.routes}
            replies=[]
            for route,method,path,query in [('market_proxy','GET','status','redirect'),('agent_proxy','GET','events','denied'),
                                           ('market_proxy','POST','quote/retry',''),('market_proxy','GET','status','denied')]:
                async def read():return b'{}'
                request=SimpleNamespace(method=method,headers=Headers({'Cookie':'fixture','Authorization':'Bearer fixture'}),
                                        url=SimpleNamespace(query=query),body=read)
                response=await handlers[route](path,request)
                replies.append((response.status_code,response.body,dict(response.headers)))
            return replies
        old=importlib.import_module(legacy().__package__+'.chart_gateway')
        with ThreadingHTTPServer(('127.0.0.1',0),Fixture) as server:
            worker=Thread(target=server.serve_forever,daemon=True)
            worker.start()
            try:
                with patch.dict(os.environ,MARKET_INTERNAL_URL=f'http://127.0.0.1:{server.server_port}/'):
                    expected=asyncio.run(replay(old))
                    wire=incoming.copy()
                    incoming.clear()
                    self.assertEqual(asyncio.run(replay(chart_gateway)),expected)
                    self.assertEqual(incoming,wire)
                    self.assertFalse(any(row[2] for row in incoming))
            finally:
                server.shutdown()
                worker.join()

    def test_websocket_origin_session_expiry_and_receive_failures(self):
        from contextlib import asynccontextmanager
        from unittest.mock import AsyncMock
        old=importlib.import_module(legacy().__package__+'.chart_gateway')
        async def run(module,scheme,origin,valid,fail):
            events=[]
            values=iter(valid)
            class Sessions:
                def valid(self,key,now):
                    events.append(('session',key,now))
                    return {'expires':30} if next(values,False) else None
                def get(self,key):
                    return self.valid(key,15.5)
                def __contains__(self,key):
                    return bool(self.valid(key,15.5))
            ws=SimpleNamespace(headers=Headers({'origin':origin,'host':'example.test'}),cookies={'fixture':'sample'},
                url=SimpleNamespace(query='symbol=US.TEST&mode=all',scheme=scheme),accept=AsyncMock(),close=AsyncMock())
            async def send(msg):
                events.append(('send',msg))
                if fail=='send':raise RuntimeError('closed')
            async def receive():
                if fail=='disconnect':return {'type':'websocket.disconnect'}
                await asyncio.Event().wait()
            ws.send_text=send
            ws.receive=receive
            @asynccontextmanager
            async def connect(url,**options):
                events.append(('open',url,options))
                if fail=='open':raise OSError('offline')
                async def frames():
                    if fail=='disconnect':
                        await asyncio.Event().wait()
                    for msg in ('one','two','three'):
                        yield msg
                    if fail=='source':raise ValueError('upstream')
                try:yield frames()
                finally:events.append(('exit',))
            app=FastAPI()
            module.register_chart_gateway(app,Sessions(),'fixture')
            stream=next(r.endpoint for r in app.routes if r.path=='/api/market/stream')
            with patch('time.time',return_value=15.5),patch('websockets.legacy.client.connect',connect):
                await stream(ws)
            return events,ws.accept.await_count,ws.close.await_args_list
        for scheme,origin in [('ws','https://example.test'),('wss','https://elsewhere.test'),('wss','https://example.test')]:
            for valid in ([False],[True,False],[True,True,True,False],[True]*5):
                for failure in ('','open','source','send','disconnect'):
                    with self.subTest(scheme=scheme,origin=origin,valid=valid,failure=failure):
                        args=(scheme,origin,valid,failure)
                        self.assertEqual(asyncio.run(run(old,*args)),asyncio.run(run(chart_gateway,*args)))
