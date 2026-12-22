"""Fixed destinations for trial quotes and the permitted workstation's chart."""
import asyncio
from ipaddress import IPv4Address
import os
import socket


async def pipe(reader, writer):
    while block := await reader.read(65536):
        writer.write(block)
        await writer.drain()


async def relay(reader, writer, host='moomoo-opend', port=11111):
    peer = None
    tasks = []
    try:
        upstream, peer = await asyncio.wait_for(
            asyncio.open_connection(host, port), timeout=8
        )
        tasks = [asyncio.create_task(pipe(reader, peer)),
                 asyncio.create_task(pipe(upstream, writer))]
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
    except (OSError, asyncio.TimeoutError):
        pass
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        writer.close()
        if peer:
            peer.close()


async def main():
    # Never publish the OpenD listener on the LAN-facing bridge.
    address = socket.gethostbyname('review-quote-link')
    server = await asyncio.start_server(relay, address, 11111)
    if not os.getenv('REVIEW_CLIENT'):
        async with server:
            await server.serve_forever()
        return

    client = str(IPv4Address(os.environ['REVIEW_CLIENT']))

    async def chart(reader, writer):
        if writer.get_extra_info('peername')[0] != client:
            writer.close()
            return
        await relay(reader, writer, 'nas-market-v2-review', 8000)

    http = await asyncio.start_server(chart, '0.0.0.0', 28088)
    async with server, http:
        await asyncio.gather(server.serve_forever(), http.serve_forever())


if __name__ == '__main__':
    asyncio.run(main())
