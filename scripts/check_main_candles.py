"""Run the V1/Rust pixel and coordinate comparison in headless Chrome."""
import argparse
import asyncio
from contextlib import contextmanager, ExitStack
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import urlopen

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
def serve(bundle, port):
    if bundle == 'development':
        with process(['node_modules/.bin/vite', '--host', '127.0.0.1', '--port', str(port), '--strictPort']) as child:
            yield child
        return
    with tempfile.TemporaryDirectory() as dist:
        # Build the same test entry with the production dependency exports.
        build = """import { build } from 'vite';
        await build({logLevel:'warn',build:{target:'esnext',emptyOutDir:true,outDir:process.argv[1],
                     rollupOptions:{input:'tests/main-candle-parity.html'}}});"""
        subprocess.run(['node', '--input-type=module', '-e', build, dist], cwd=WEB, check=True)
        with process([sys.executable, '-m', 'http.server', str(port), '--bind', '127.0.0.1', '--directory', dist]) as child:
            yield child


def check_bundle(chrome, bundle):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    url = f'http://127.0.0.1:{port}/tests/main-candle-parity.html'
    with serve(bundle, port) as vite:
        wait_until(lambda: urlopen(url, timeout=1).close(), vite)
        for ratio in [1, 2]:
            with ExitStack() as stack:
                profile = stack.enter_context(tempfile.TemporaryDirectory(ignore_cleanup_errors=True))
                args = [chrome, '--headless', '--disable-dev-shm-usage', '--no-proxy-server',
                        '--remote-debugging-port=0', '--user-data-dir='+profile,
                        f'--force-device-scale-factor={ratio}']
                if os.getuid() == 0 or os.getenv('CHROME_NO_SANDBOX') == '1':
                    args.append('--no-sandbox')
                child = stack.enter_context(process([*args, url]))
                dev_port = wait_until(lambda: (Path(profile)/'DevToolsActivePort').read_text().splitlines()[0], child)
                def debugger():
                    with urlopen(f'http://127.0.0.1:{dev_port}/json/list', timeout=2) as res:
                        return next(page['webSocketDebuggerUrl'] for page in json.load(res) if page['url'] == url)
                count = asyncio.run(outcome(wait_until(debugger, child)))
                print(f'{bundle} DPR {ratio}: {count} matched chart scenarios')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', choices=('development', 'production', 'both'), default='both')
    bundle = parser.parse_args().bundle
    chrome = shutil.which('chromium') or shutil.which('google-chrome')
    if not chrome:
        raise RuntimeError('Chromium or Google Chrome is required')
    for mode in (('development', 'production') if bundle == 'both' else (bundle,)):
        check_bundle(chrome, mode)


if __name__ == '__main__':
    main()
