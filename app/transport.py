"""Run exactly one chart or TLS trading ASGI application on the Rust HTTP transport."""
import argparse
import asyncio
import os
import signal
from pathlib import Path

from granian.constants import HTTPModes, Interfaces, SSLProtocols
from granian.server.embed import Server


def chart_proxy(app, trusted_hosts):
    from granian.utils.proxies import _Forwarders
    trusted = _Forwarders(trusted_hosts)

    def forwarded(scope, receive, send):
        client = scope.get('client')
        if scope['type'] != 'lifespan' and (client[0] if client else None) in trusted:
            # The application's original transport uses the final header of each
            # name and accepts a trusted protocol header independently of the chain.
            headers = dict(scope['headers'])
            protocol = headers.get(b'x-forwarded-proto', b'').decode('latin1').strip()
            if protocol in ('http','https','ws','wss'):
                scope['scheme'] = protocol.replace('http','ws') if scope['type']=='websocket' else protocol
            if b'x-forwarded-for' in headers:
                host = trusted.get_client_host(headers[b'x-forwarded-for'].decode('latin1'))
                if host:
                    scope['client'] = (host,0)
        return app(scope,receive,send)
    return forwarded


async def serve(role, host, port):
    options = {}
    if role == 'trade':
        from .trade_api import app
        options.update(ssl_cert=Path(os.getenv('TRADING_TLS_CERT','/tls/cert.pem')),
                       ssl_key=Path(os.getenv('TRADING_TLS_KEY','/tls/key.pem')),
                       ssl_protocol_min=SSLProtocols.tls12)
    else:
        from .main import app
        app = chart_proxy(app, os.getenv('FORWARDED_ALLOW_IPS', '127.0.0.1'))

    server = Server(app, address=host, port=port, interface=Interfaces.ASGI,
                    http=HTTPModes.http1, websockets=True, log_access=role=='chart', **options)
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, server.stop)
    await server.serve()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('role', choices=('chart','trade'))
    parser.add_argument('--host', default='0.0.0.0')
    parser.add_argument('--port', type=int)
    args = parser.parse_args()
    port = args.port if args.port is not None else (8443 if args.role=='trade' else 8000)
    asyncio.run(serve(args.role, args.host, port))
