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


BUILTIN_FEED_MODULES = {'app.opend_market', 'app.market_data', 'app.tencent_archive',
                        'app.alpaca_data', 'app.market_analytics'}


def scanner_feed_identity(routes):
    if all(type(feed.provider).__module__ in BUILTIN_FEED_MODULES
           for feeds in routes.routes.values() for feed in feeds.values()):
        return routes.identity
    return None


def chart_cache_config(main):
    """Snapshot built-in provider attributes once, without opening a data connection."""
    series = {}
    for market, symbol in (('US', 'US.AAPL'), ('CN', 'SH.600000')):
        history = main.market_data.for_market(symbol)
        if getattr(history.provider, 'history_status', None):
            continue
        for basis in dict.fromkeys((history.adjustment, 'none')):
            if basis not in history.provider.adjustments:
                continue
            with history.using_adjustment(basis):
                for period in main.PERIODS:
                    series[f'{market}:{period}:{basis}'] = dict(
                        default_days=main.default_history_days(period, symbol),
                        retention_days=main.retention_days(period, symbol),
                        label=history.time_label(symbol, period),
                        metadata=main.market_data.metadata(symbol, period),
                    )
    return dict(series=series, refresh=main.REFRESH, lookback=main.HISTORY_LOOKBACK_DAYS)


def watchlist_sources(routes):
    # These built-in adapters fix their source ID at construction. Extension
    # providers can expose a runtime-dependent ID and resolve it per request.
    result = {}
    for market in ('CN', 'US'):
        sources = []
        for capability in ('catalog', 'names'):
            provider = routes.for_market(market, capability).provider
            sources.append(provider.source_id if type(provider).__module__ in BUILTIN_FEED_MODULES else None)
        result[market] = sources
    return result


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
    class ProviderPipe:
        def __init__(self, writer, fields):
            self.writer = writer
            self.query_params = dict(zip(('symbol', 'period', 'mode'), fields, strict=True))

        async def accept(self):
            self.writer.write(b'A\n')
            await self.writer.drain()

        async def send_json(self, message):
            payload = json.dumps(message, ensure_ascii=False, separators=(',', ':'))
            self.writer.write(b'M' + payload.encode('utf-8') + b'\n')
            await self.writer.drain()

        async def close(self, code):
            self.writer.write(f'C{code}\n'.encode('ascii'))
            await self.writer.drain()

    async def receive(reader, writer):
        tasks = []
        try:
            size = int.from_bytes(await reader.readexactly(4), 'big')
            if size > 1_048_576:
                return
            pipe = ProviderPipe(writer, json.loads(await reader.readexactly(size)))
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
    from fastapi.encoders import jsonable_encoder
    from starlette.responses import JSONResponse

    async def receive(reader, writer):
        try:
            size = int.from_bytes(await reader.readexactly(4), 'big')
            if size > 1_048_576:
                return
            method, args = json.loads(await reader.readexactly(size))
            try:
                value = await dispatch(method, args)
                if isinstance(value, JSONResponse):
                    status, payload = value.status_code, value.body
                else:
                    status, payload = 200, JSONResponse(jsonable_encoder(value)).body
            except HTTPException as exc:
                status, payload = exc.status_code, JSONResponse({'detail': exc.detail}).body
            writer.write(status.to_bytes(2, 'big') + payload)
            await writer.drain()
        except (ConnectionError, asyncio.IncompleteReadError):
            pass
        finally:
            writer.close()

    return await asyncio.start_unix_server(receive, path=path)


def market_worker(main):
    """Bind only the methods accepted by the public Rust market listener."""
    from datetime import date
    sync = {name: getattr(main, name) for name in (
        'status', 'retry_quote', 'depth', 'order_flow', 'capital_flow', 'classified_vwap',
        'option_volume_profile', 'search_symbols', 'chip_summary',
    )}
    asynchronous = {name: getattr(main, name) for name in (
        'quotes', 'bars_response', 'bars_window', 'older_bars', 'indicators', 'opening_range', 'import_watchlists',
    )}

    async def dispatch(method, args):
        if method in sync:
            return await asyncio.to_thread(sync[method], *args)
        if method in asynchronous:
            return await asynchronous[method](*args)
        if method == 'strategy_evaluate':
            return await main.strategy_evaluate(main.StrategyEvaluation.model_validate(args[0]))
        if method in ('python_indicator', 'validate_python_indicator'):
            request = main.PythonIndicatorRequest.model_validate(args[0])
            if method == 'validate_python_indicator':
                return await asyncio.to_thread(main.validate_python_indicator, request)
            return await main.python_indicator(request)
        if method == 'time_grid':
            symbol, period, mode, day, label = args
            return await main.app.state.time_grid(symbol, period, mode, date.fromisoformat(day), label)
        return await main.app.state.scanner_dispatch(method, args)
    return dispatch


async def broker_read_socket(path, rpc, strategy_reads):
    from fastapi import HTTPException
    from pydantic import TypeAdapter, ValidationError
    price_type = TypeAdapter(float)
    arguments = {'strategy_list': 0, 'strategy_events': 1, 'state': 1, 'accounts': 0, 'preferences': 0, 'journal': 2,
                 'snapshot': 2, 'quote': 1, 'option_chain': 2, 'nearest_option': 3, 'option_size': 6}

    async def dispatch(method, args):
        if not isinstance(args, list) or arguments.get(method) != len(args):
            raise HTTPException(422, '请求字段或格式不正确')
        if method in strategy_reads:
            return await strategy_reads[method](*args)
        if method in ('option_chain', 'nearest_option', 'option_size'):
            index = 2 if method == 'option_size' else 0
            if not args[index].isascii():
                args[index] = args[index].upper()
        if method == 'option_size' and isinstance(args[-1], str):
            try:
                args[-1] = price_type.validate_python(args[-1])
            except ValidationError:
                raise HTTPException(422, '请求字段或格式不正确')
        return await rpc(method, *args)

    return await worker_socket(path, dispatch)


async def broker_command_socket(path, rpc, strategies, strategy_writes):
    from fastapi import HTTPException
    arguments = {name: 2 if name == 'strategy_arm' else 1 for name in strategy_writes}
    arguments.update({'unlock': 3, 'lock': 0, 'preview': 2, 'commit': 3, 'reconcile': 1,
                 'acknowledge_unknown': 2, 'resume_protection': 2, 'preferences': 1})

    async def dispatch(method, args):
        if not isinstance(args, list) or arguments.get(method) != len(args):
            raise HTTPException(422, '请求字段或格式不正确')
        if method in strategy_writes:
            return await strategy_writes[method](*args)
        if method == 'lock':
            strategies.disarm_all()
        if method in ('reconcile', 'acknowledge_unknown', 'resume_protection'):
            args = [value if isinstance(value, str) else str(value) for value in args]
        return await rpc(method, *args)

    return await worker_socket(path, dispatch)


async def serve(role, host, port):
    options = {}
    socket = os.getenv('NAS_MARKET_UPSTREAM_SOCKET')
    secure = role == 'trade'
    if secure:
        from .trade_api import app
        app_prepare, app_logout, app_rpc = app.state.prepare_login, app.state.finish_logout, app.state.broker_rpc
        strategies = app.state.strategies
        strategy_reads, strategy_writes = app.state.strategy_reads, app.state.strategy_writes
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
        from starlette.responses import JSONResponse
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
            await login_reset_socket(Path(socket).with_name('login-reset.sock'), app_prepare, app_logout),
            await broker_read_socket(Path(socket).with_name('broker-read.sock'), app_rpc, strategy_reads),
            await broker_command_socket(Path(socket).with_name('broker-command.sock'), app_rpc, strategies, strategy_writes),
        ):
            await server.serve()
    elif socket:
        async with (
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
