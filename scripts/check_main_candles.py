"""Run the V1/Rust pixel and coordinate comparison in headless Chrome."""
import argparse
import asyncio
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote
from urllib.request import Request, urlopen

import websockets

WEB = Path(__file__).resolve().parents[1] / 'web'


@contextmanager
def process(args):
    with subprocess.Popen(args, cwd=WEB, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as child:
        try:
            yield child
        finally:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()


def wait_until(operation, child):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if child.poll() is not None:
            raise RuntimeError(f'{child.args[0]} exited ({child.returncode})')
        try:
            return operation()
        except (OSError, IndexError, StopIteration):
            time.sleep(.1)
    raise TimeoutError(f'Connecting to {child.args[0]}')


@contextmanager
def browser_page(url, flags):
    # Ubuntu's chromium launcher may run in a separate /tmp namespace. Query
    # the debugging endpoint directly, and only retry failures during startup.
    failures = []
    for binary in dict.fromkeys(filter(None, map(shutil.which, ('google-chrome', 'chromium')))):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile:
            with socket.socket() as probe:
                probe.bind(('127.0.0.1', 0))
                port = probe.getsockname()[1]
            args = [binary, '--headless', '--disable-dev-shm-usage', '--no-proxy-server',
                    '--disable-background-networking', '--remote-debugging-address=127.0.0.1',
                    f'--remote-debugging-port={port}', '--user-data-dir='+profile, *flags, 'about:blank']
            with process(args) as child:
                try:
                    # A slow initial page load can keep its target URL blank. Wait
                    # for the browser, then create and attach to our own tab by ID.
                    wait_until(lambda: urlopen(f'http://127.0.0.1:{port}/json/version', timeout=2).close(), child)
                    request = Request(f'http://127.0.0.1:{port}/json/new?'+quote(url, safe=''), method='PUT')
                    with urlopen(request, timeout=15) as res:
                        endpoint = json.load(res)['webSocketDebuggerUrl']
                except (OSError, RuntimeError) as exc:
                    failures.append(str(exc))
                    continue
                yield endpoint
                return
    raise RuntimeError('Headless browser startup failed: '+', '.join(failures or ['no Chrome or Chromium executable']))


async def outcome(debugger):
    async with websockets.connect(debugger) as ws:
        expression = 'JSON.stringify(document.body?.dataset || {})'
        # Each visual scenario waits for two paint frames. Allow slower CI
        # renderers to run the full suite at each device pixel ratio.
        last_progress = None
        deadline = time.monotonic() + 90
        i = 0
        while time.monotonic() < deadline:
            i += 1
            await ws.send(json.dumps(dict(id=i, method='Runtime.evaluate', params=dict(expression=expression))))
            response = json.loads(await asyncio.wait_for(ws.recv(), timeout=10))
            state = json.loads(response['result']['result']['value'])
            progress = state.get('progress')
            if progress != last_progress:
                deadline = time.monotonic() + 90
                last_progress = progress
            if 'error' in state:
                raise RuntimeError(state['error'])
            if 'result' in state:
                return int(state['result'])
            await asyncio.sleep(.1)
        raise TimeoutError(f'No chart comparison progress for 90 seconds (last scenario {last_progress!r})')


@contextmanager
def serve(bundle, port, entry="main-candle-parity"):
    if bundle == 'development':
        with process(['node_modules/.bin/vite', '--host', '127.0.0.1', '--port', str(port), '--strictPort']) as child:
            yield child
        return
    with tempfile.TemporaryDirectory() as dist:
        # Build the same test entry with the production dependency exports.
        build = """import { build } from 'vite';
        await build({logLevel:'warn',build:{target:'esnext',emptyOutDir:true,outDir:process.argv[1],
                     rollupOptions:{input:'tests/'+process.argv[2]+'.html'}}});"""
        subprocess.run(['node', '--input-type=module', '-e', build, dist, entry], cwd=WEB, check=True)
        with process([sys.executable, '-m', 'http.server', str(port), '--bind', '127.0.0.1', '--directory', dist]) as child:
            yield child


def check_bundle(bundle, series_only=False):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    entry = 'series-api' if series_only else 'main-candle-parity'
    url = f'http://127.0.0.1:{port}/tests/{entry}.html'
    with serve(bundle, port, entry) as vite:
        wait_until(lambda: urlopen(url, timeout=1).close(), vite)
        for ratio in ([1] if series_only else [1, 2]):
            flags = [f'--force-device-scale-factor={ratio}']
            if os.getuid() == 0 or os.getenv('CHROME_NO_SANDBOX') == '1':
                flags.append('--no-sandbox')
            with browser_page(url, flags) as endpoint:
                count = asyncio.run(outcome(endpoint))
                if series_only:
                    print(f'{bundle} series API passed', flush=True)
                else:
                    print(f'{bundle} DPR {ratio}: {count} matched chart scenarios', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', choices=('development', 'production', 'both'), default='both')
    parser.add_argument('--series-only', action='store_true', help='Check series binding and autoscale without the visual replay')
    args = parser.parse_args()
    bundle = args.bundle
    for mode in (('development', 'production') if bundle == 'both' else (bundle,)):
        check_bundle(mode, args.series_only)


if __name__ == '__main__':
    main()
