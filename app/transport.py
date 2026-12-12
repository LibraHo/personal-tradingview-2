"""Run exactly one chart or TLS trading ASGI application on the Rust HTTP transport."""
import argparse
import asyncio
import json
import os
import secrets
import signal
from pathlib import Path

from granian.constants import HTTPModes, Interfaces, SSLProtocols
from granian.server.embed import Server
from nasmarket_scan_native import chart_cache_config, scanner_feed_identity, watchlist_sources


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


def socket_peer(app, header, secure=False):
    async def restored(scope, receive, send):
        if scope['type'] != 'lifespan':
            # The listener replaces this per-launch field on every proxied request.
            values = [value for name, value in scope['headers'] if name == header]
            if len(values) != 1:
                raise RuntimeError('Missing or duplicate chart listener connection metadata')
            peer, port, local, local_port = values[0].decode('ascii').split()
            scope['headers'] = [(k, v) for k, v in scope['headers'] if k != header]
            scope['client'] = (peer, int(port))
            scope['server'] = (local, int(local_port))
            if secure:
                scope['scheme'] = 'wss' if scope['type'] == 'websocket' else 'https'
        return await app(scope, receive, send)
    return restored


async def login_reset_socket(path, prepare, finish_logout):
    from fastapi import HTTPException

    async def reset(reader, writer):
        try:
            action = await reader.readexactly(1)
            try:
                if action == b'L':
                    await prepare()
                    reply = (200, '')
                elif action == b'O':
                    reply = (200, await finish_logout())
                else:
                    return
            except HTTPException as exc:
                reply = (exc.status_code,exc.detail)
            except Exception:
                return  # The listener returns the original generic server error.
            writer.write(json.dumps(reply, ensure_ascii=False).encode('utf-8'))
            await writer.drain()
        except (ConnectionError,asyncio.IncompleteReadError):
            pass
        finally:
            writer.close()
    return await asyncio.start_unix_server(reset, path=path)


async def quote_stream_socket(path, main):
    """Only the authenticated Rust listener owns the network WebSocket."""
    from nasmarket_scan_native import ProviderPipe, worker_size

    async def receive(reader, writer):
        tasks = []
        try:
            size = worker_size(await reader.readexactly(4))
            if size is None:
                return
            pipe = ProviderPipe(writer, await reader.readexactly(size))
            # Cancel a pending queue read immediately when the public client leaves.
            tasks = [asyncio.create_task(main.run_chart_stream(pipe, '')),
                     asyncio.create_task(reader.read(1))]
            done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
            for task in done:
                task.result()
        except (ConnectionError, asyncio.IncompleteReadError):
            pass
        finally:
            for task in tasks:
                task.cancel()
            writer.close()
            await asyncio.gather(*tasks, return_exceptions=True)

    return await asyncio.start_unix_server(receive, path=path)


async def worker_socket(path, dispatch):
    from fastapi import HTTPException
    from nasmarket_scan_native import worker_call, worker_reply, worker_size

    async def receive(reader, writer):
        try:
            size = worker_size(await reader.readexactly(4))
            if size is None:
                return
            request = await reader.readexactly(size)
            try:
                value = await worker_call(dispatch, request)
            except HTTPException as exc:
                frame = worker_reply(exc, True)
            else:
                frame = worker_reply(value, False)
            writer.write(frame)
            await writer.drain()
        except (ConnectionError, asyncio.IncompleteReadError):
            pass
        finally:
            writer.close()

    return await asyncio.start_unix_server(receive, path=path)


def market_worker(main):
    from functools import partial
    from nasmarket_scan_native import market_dispatch
    return partial(market_dispatch, main)


async def broker_read_socket(path, rpc, broker_reads):
    from functools import partial
    from pydantic import TypeAdapter
    from nasmarket_scan_native import broker_read_dispatch
    return await worker_socket(path, partial(broker_read_dispatch, rpc, broker_reads, TypeAdapter(float)))


async def broker_command_socket(path, rpc, strategies, broker_writes):
    from functools import partial
    from nasmarket_scan_native import broker_write_dispatch
    return await worker_socket(path, partial(broker_write_dispatch, rpc, strategies, broker_writes))


async def serve(role, host, port):
    options = {}
    socket = os.getenv('NAS_MARKET_UPSTREAM_SOCKET')
    secure = role == 'trade'
    if secure:
        from .trade_api import app
        app_prepare, app_logout, app_rpc = app.state.prepare_login, app.state.finish_logout, app.state.broker_rpc
        strategies = app.state.strategies
        broker_reads = {**app.state.strategy_reads, **getattr(app.state, 'opend_reads', {})}
        broker_writes = {**app.state.strategy_writes, **getattr(app.state, 'opend_writes', {})}
        broker_source = app.state.engine.config.source_id
        if not socket:
            options.update(ssl_cert=Path(os.getenv('TRADING_TLS_CERT','/tls/cert.pem')),
                           ssl_key=Path(os.getenv('TRADING_TLS_KEY','/tls/key.pem')),
                           ssl_protocol_min=SSLProtocols.tls12)
    else:
        from . import main
        app = main.app
        archive_provider = app.state.archive_provider
    if socket:
        from functools import partial
        from nasmarket_scan_native import analysis_dispatch
        from starlette.responses import JSONResponse
        # The two supervised services share a directory, but never a job registry.
        analysis_path = Path(socket).with_suffix('.analysis.sock')
        analysis = partial(analysis_dispatch, app.state.analysis_handlers)
        # Capture the routes installed for this provider configuration before wrapping ASGI.
        schema = JSONResponse(app.openapi()).body.decode('utf-8')
    if not secure:
        app = chart_proxy(app, os.getenv('FORWARDED_ALLOW_IPS', '127.0.0.1'))
    if socket:
        options['uds'] = Path(socket)
        header = 'x-nas-market-peer-' + secrets.token_hex(16)
        from .entry_urls import https_origin
        config = {'peer_header':header,'public_origin':https_origin('PUBLIC_TRADING_URL'), 'schema':schema}
        import mimetypes
        config['js_mime'] = mimetypes.guess_type('asset.js')[0]
        if secure:
            from urllib.request import OpenerDirector, getproxies, proxy_bypass
            from .trade_api import ROOT
            config['broker_source'] = broker_source
            config['upstream_user_agent'] = dict(OpenerDirector().addheaders)['User-agent']
            upstream = os.getenv('MARKET_INTERNAL_URL', 'http://market:8000').rstrip('/')
            config['market_loopback'] = (upstream == 'http://127.0.0.1:8000'
                                         and ('http' not in getproxies() or proxy_bypass('127.0.0.1:8000')))
            config.update(credential_root=str(ROOT.resolve()), database=os.getenv('DB_PATH', '/data/market.sqlite3'), index=str(Path(__file__).resolve().parent / 'static' / 'index.html'))
        else:
            from .main import DB, STATIC, market_data, RETENTION_DAYS, DAILY_RETENTION_DAYS, LONG_RETENTION_DAYS
            config.update(index=str(STATIC.resolve() / 'index.html'),database=str(Path(DB).resolve()),
                          lan_origin=https_origin('TRADING_URL'),
                          cache_retention=[RETENTION_DAYS, DAILY_RETENTION_DAYS, LONG_RETENTION_DAYS],
                          archive_provider=archive_provider,
                          watch_sources=watchlist_sources(market_data),
                          scanner_feed=scanner_feed_identity(market_data))
            if config['scanner_feed'] is not None:
                from .main import scan_service
                from nasmarket_scan_native import scan_market_menu
                config['chart_cache'] = chart_cache_config(main)
                config['scanner_market_menu'] = JSONResponse(scan_market_menu(scan_service.market_sources())).body.decode('utf-8')
        options['uds'].with_suffix('.json').write_text(json.dumps(config), encoding='utf-8')
        app = socket_peer(app, header.encode('ascii'), secure)

    server = Server(app, address=host, port=port, interface=Interfaces.ASGI,
                    http=HTTPModes.http1, websockets=True, log_access=role=='chart', **options)
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, server.stop)
    if secure and socket:
        # This socket has no public TCP route. The directory is unique to the supervised pair.
        async with (
            await worker_socket(analysis_path, analysis),
            await login_reset_socket(Path(socket).with_name('login-reset.sock'), app_prepare, app_logout),
            await broker_read_socket(Path(socket).with_name('broker-read.sock'), app_rpc, broker_reads),
            await broker_command_socket(Path(socket).with_name('broker-command.sock'), app_rpc, strategies, broker_writes),
        ):
            await server.serve()
    elif socket:
        async with (
            await worker_socket(analysis_path, analysis),
            await worker_socket(Path(socket).with_name('scanner.sock'), market_worker(main)),
            await quote_stream_socket(Path(socket).with_name('quote-stream.sock'), main),
        ):
            await server.serve()
    else:
        await server.serve()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('role', choices=('chart','trade'))
    parser.add_argument('--host', default='0.0.0.0')
    parser.add_argument('--port', type=int)
    args = parser.parse_args()
    port = args.port if args.port is not None else (8443 if args.role=='trade' else 8000)
    asyncio.run(serve(args.role, args.host, port))
