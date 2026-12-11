"""Compare chart reverse-proxy scope values with the V1 ASGI transport."""
import asyncio
import unittest
from app.transport import chart_proxy, socket_peer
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


    def test_private_connection_metadata_precedes_proxy_trust(self):
        async def inspect(scope, receive, send):
            return scope

        async def run():
            field = b'x-private-field'
            headers = [(b'x-forwarded-for', b'192.0.2.8'), (b'x-forwarded-proto', b'https'),
                       (b'x-nas-market-socket', b'client value')]
            wrapper = socket_peer(chart_proxy(inspect, '127.0.0.1'), field)
            for protocol in ('http', 'websocket'):
                for peer in ('127.0.0.1', '192.0.2.18'):
                    physical = (peer + ' 3456 127.0.0.1 8000').encode('ascii')
                    raw = dict(type=protocol, scheme='ws' if protocol=='websocket' else 'http',
                               headers=[*headers, (field, physical)])
                    scope = await wrapper(raw, None, None)
                    self.assertEqual(scope['server'], ('127.0.0.1',8000))
                    self.assertEqual(scope['client'], ('192.0.2.8',0) if peer=='127.0.0.1' else (peer,3456))
                    self.assertEqual(scope['headers'], headers)
                    if peer=='127.0.0.1':
                        self.assertEqual(scope['scheme'], 'https' if protocol=='http' else 'wss')
                for invalid in (headers, [*headers, (field,b'one'), (field,b'two')]):
                    with self.assertRaises(RuntimeError):
                        await wrapper(dict(type=protocol, headers=invalid), None, None)
            lifespan = {'type':'lifespan'}
            self.assertIs(await wrapper(lifespan,None,None), lifespan)
        asyncio.run(run())

    def test_trade_private_socket_preserves_secure_http_and_websocket_urls(self):
        async def inspect(scope,receive,send):
            return scope
        wrapper = socket_peer(inspect,b'x-socket-peer',secure=True)
        for mode,scheme in (('http','https'),('websocket','wss')):
            headers = [(b'x-forwarded-proto',b'http'),(b'x-socket-peer',b'::1 56431 ::1 8443')]
            scope = asyncio.run(wrapper(dict(type=mode,scheme='http',headers=headers),None,None))
            self.assertEqual((scope['scheme'],scope['server'],scope['client']), (scheme,('::1',8443),('::1',56431)))
            self.assertEqual(scope['headers'],headers[:1])
