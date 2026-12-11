"""Exercise the actual trading HTTP middleware without contacting the broker or an upstream."""
import asyncio
import importlib.util
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi import HTTPException, Request
from fastapi.responses import Response
from fastapi.testclient import TestClient
from test_trade_api import COOKIE, create_app
from test_trading import FakeBroker


def replay(factory):
    with tempfile.TemporaryDirectory() as directory:
        app = factory(directory,FakeBroker())
        with TestClient(app,base_url='https://testserver') as client:
            login = client.post('/api/trade/setup', headers={'origin':'https://testserver'},
                                json={'password':'fixture-platform-password','setup_code':Path(directory,'setup-code.txt').read_text()})
            assert login.status_code == 200
            token = login.cookies.get(COOKIE)
            csrf = login.json()['csrf']
            middleware = next(m.kwargs['dispatch'] for m in app.user_middleware if 'dispatch' in m.kwargs)

            async def downstream(req):
                return Response('owner' if getattr(req.state,'owner',None) else 'public')

            results = []
            # The upstreams are replaced by a sentinel. The drawing path keeps its own token check.
            with patch('app.drawing_api.authenticate',side_effect=HTTPException(401,'fixture drawing token required')) as drawing:
                for method, path, scheme, signed, origin, token_header, length, site, expected in [
                    ('GET','/health','http',False,'',False,'0','',426),
                    ('GET','/chart','https',False,'',False,'','',200),
                    ('GET','/api/trade/auth','https',False,'',False,'0','',200),
                    ('POST','/api/trade/login','https',False,'https://alias.invalid',False,'100','same-origin',200),
                    ('GET','/api/market/settings/theme','https',False,'',False,'0','',200),
                    ('PUT','/api/market/settings/theme','https',False,'https://testserver',False,'12','',200),
                    ('GET','/api/trade/state','https',False,'',False,'0','',401),
                    ('GET','/api/trade/state','https',True,'',False,'0','',200),
                    ('HEAD','/api/market/settings/theme','https',False,'',False,'0','',401),
                    ('OPTIONS','/api/trade/state','https',True,'',False,'0','',403),
                    ('POST','/api/trade/preview','https',True,'https://testserver',True,'32768','same-origin',200),
                    ('POST','/api/trade/preview','https',True,'https://testserver',False,'12','same-origin',403),
                    ('POST','/api/trade/preview','https',True,'https://testserver',True,'32769','same-origin',413),
                    ('POST','/api/trade/preview','https',True,'https://testserver',True,'12','cross-site',403),
                    ('PUT','/api/market/review/days','https',True,'https://testserver',True,'524288','',200),
                    ('PUT','/api/market/review/days','https',True,'https://testserver',True,'524289','',413),
                    ('PATCH','/api/v1/review/days/sample','https',False,'',False,'49213','',200),
                    ('GET','/api/drawings/capabilities','https',False,'',False,'0','',401),
                    ('GET','/health','https',False,'',False,'invalid','',400),
                ]:
                    headers = {'host':'testserver','origin':origin,'content-length':length,'sec-fetch-site':site}
                    if signed:
                        headers['cookie'] = f'{COOKIE}={token}'
                    if token_header:
                        headers['x-csrf-token'] = csrf
                    request = Request({'type':'http','scheme':scheme,'method':method,'root_path':'','path':path,
                                       'query_string':b'','headers':[(k.encode(),v.encode()) for k,v in headers.items()]})
                    response = asyncio.run(middleware(request,downstream))
                    assert response.status_code == expected, (method,path,expected,response.status_code)
                    results.append((response.status_code,response.body,dict(response.headers)))
            assert drawing.call_count == 1
            return results


class GatewayPolicyTests(unittest.TestCase):
    def test_gateway_admission_and_response_headers(self):
        with patch.dict(os.environ,{'PUBLIC_TRADING_URL':'https://alias.invalid'}):
            result = replay(create_app)
            self.assertEqual(len(result),19)
            if not (root := os.getenv('NAS_MARKET_V1_REFERENCE')):
                return
            with tempfile.TemporaryDirectory() as directory, patch.dict(os.environ,{'TRADING_DATA_DIR':directory}):
                spec = importlib.util.spec_from_file_location('app._original_gateway_policy',Path(root)/'app/trade_api.py')
                prior = importlib.util.module_from_spec(spec)
                sys.modules[spec.name] = prior
                self.addCleanup(sys.modules.pop,spec.name)
                spec.loader.exec_module(prior)
                expected = replay(prior.create_app)
                for (status, body, headers), (old_status, old_body, old_headers) in zip(result, expected):
                    self.assertEqual((status, body), (old_status, old_body))
                    if 'content-security-policy' in old_headers:
                        # The V2 chart already requires same-origin WASM on the secure page.
                        old_headers['content-security-policy'] = old_headers['content-security-policy'].replace(
                            "script-src 'self';", "script-src 'self' 'wasm-unsafe-eval';")
                    self.assertEqual(headers, old_headers)
