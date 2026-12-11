"""Public request policy and rendered entry compared to the frozen V1 application."""
import asyncio
from concurrent.futures import ThreadPoolExecutor
import importlib
import os
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

from fastapi import Request, Response
from app import drawing_api, main
from test_order_preview_parity import legacy


def reference(module):
    return importlib.import_module(legacy().__package__ + '.' + module)


class MarketGatewayTests(unittest.TestCase):
    def test_request_policy_matches_v1(self):
        old = reference('main')
        async def dispatch(module, method, path, headers):
            req = Request(dict(type='http', method=method, path=path, scheme='http', server=('testserver',80),
                               query_string=b'', headers=[(k.encode(),v.encode()) for k,v in headers]))
            async def next_request(_req):
                return Response('accepted', status_code=202)
            res = await module.auth(req, next_request)
            return res.status_code, res.body
        async def compare():
            headers = [
                [], [('origin','http://testserver')], [('origin','https://another.invalid')],
                [('origin','https://another.invalid'),('sec-fetch-site','same-origin')],
                [('origin','http://testserver'),('sec-fetch-site','cross-site')],
                [('authorization','Bearer '+token),('content-length','32768')],
                [('authorization','Bearer '+token),('content-length','32769')],
                [('authorization','Bearer '+token),('content-length','bad')],
                [('authorization','Bearer '+token),('content-length','-1')],
                [('content-length','bad')],
            ]
            for path in ('/api/scanner/test','/api/review/test','/api/market-analysis/test','/api/settings/theme',
                         '/api/settings/theme-more','/api/drawings/test','/api/v1/drawings/test','/chart'):
                for method in ('GET','POST','OPTIONS'):
                    for extra in headers:
                        for identity in ([],[('x-user','reader')]):
                            args = method,path,extra+identity
                            self.assertEqual(await dispatch(main,*args), await dispatch(old,*args), args)
        token = 'a'*35
        with patch.dict(os.environ, {'DRAWING_API_TOKEN':token,'TRUSTED_USER_HEADER':'X-User'}):
            asyncio.run(compare())

    def test_public_html_and_headers(self):
        old = reference('main')
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for markup in ('<html lang="zh"><html other>', '<html>', '<!DOCTYPE html>\n<html lang=en>行情'):
                (root/'index.html').write_text(markup)
                for origin in ('', "https://a&b", 'https://例子.invalid:8443/a?b=c'):
                    responses = []
                    for module in (old, main):
                        with patch.object(module,'STATIC',root), patch.dict(os.environ,TRADING_URL=origin,PUBLIC_TRADING_URL=origin):
                            res = module.frontend('chart')
                            responses.append((res.status_code,res.body,res.raw_headers))
                    self.assertEqual(*responses)

    def test_drawing_credentials_round_trip_and_concurrent_first_use(self):
        old = reference('drawing_api')
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)/'nested'/'token'
            with patch.dict(os.environ,DRAWING_API_TOKEN='',DRAWING_API_TOKEN_FILE=str(path)):
                with ThreadPoolExecutor(max_workers=12) as pool:
                    tokens = list(pool.map(lambda _: drawing_api.drawing_token(), range(48)))
                self.assertEqual(len(set(tokens)),1)
                self.assertRegex(tokens[0],re.compile(r'^[\w-]{54}$',re.ASCII))
                self.assertEqual(path.stat().st_mode & 0o777,0o600)
                self.assertEqual(old.drawing_token(),tokens[0])
                for value in ('short', 'k'*33+'\n', '\x1c'+'测'*33+'\x1f'):
                    path.write_text(value)
                    self.assertEqual(drawing_api.drawing_token(),old.drawing_token())
                path.unlink()
                self.assertEqual(old.drawing_token(),drawing_api.drawing_token())
                for configured in ('short', 'T'*32, ' '*35):
                    with patch.dict(os.environ,DRAWING_API_TOKEN=configured):
                        self.assertEqual(drawing_api.drawing_token(),old.drawing_token())
