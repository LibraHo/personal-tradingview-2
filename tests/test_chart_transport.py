"""Compare chart reverse-proxy scope values with the V1 ASGI transport."""
import asyncio
import unittest
from app.transport import chart_proxy
from uvicorn.middleware.proxy_headers import ProxyHeadersMiddleware


class ChartTransportTests(unittest.TestCase):
    def test_chart_http_and_websocket_proxy_settings_match(self):
        async def inspect(scope, receive, send):
            return scope.get('client'), scope.get('scheme')
        sources = [
            ('127.0.0.1',('127.0.0.1',999)),
            ('*',('192.0.2.1',456)),
            ('10.0.0.0/8,2001:db8::/32',('2001:db8::2',345)),
            ('127.0.0.1',('192.0.2.2',234)),
            ('unix-socket',('unix-socket',0)),
        ]
        headers = [[],[(b'x-forwarded-proto',b'https')],
                   [(b'x-forwarded-for',b'192.0.2.3, 10.0.0.2'),(b'x-forwarded-proto',b' ws ')],
                   [(b'x-forwarded-for',b'2001:db8::9'),(b'x-forwarded-proto',b'unknown')],
                   [(b'x-forwarded-proto',b'http'),(b'x-forwarded-proto',b'https'),
                    (b'x-forwarded-for',b''),(b'x-forwarded-for',b'127.0.0.1')]]
        async def run():
            for allowed,client in sources:
                old = ProxyHeadersMiddleware(inspect,trusted_hosts=allowed)
                current = chart_proxy(inspect,allowed)
                for mode in ('http','websocket','lifespan'):
                    for raw in headers:
                        scope=dict(type=mode,scheme='ws' if mode=='websocket' else 'http',client=client,headers=raw)
                        self.assertEqual(await old(dict(scope),None,None),await current(dict(scope),None,None))
        asyncio.run(run())
