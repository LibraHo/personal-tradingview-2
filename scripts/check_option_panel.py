"""Compare the mounted option ticket to V1 with offline, out-of-order replies."""
import argparse
import asyncio
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
from urllib.request import urlopen

from check_main_candles import WEB, browser_page, outcome, process, wait_until


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, default=os.getenv('NAS_MARKET_V1_TRADE_REFERENCE'))
    reference = parser.parse_args().reference
    if not reference or not (reference / 'web/src/OptionsPanel.tsx').is_file():
        parser.error('supply the frozen V1 checkout with --reference')
    build = """import { build } from 'vite';
    await build({logLevel:'warn',esbuild:{jsx:'automatic'},
      resolve:{alias:{'frozen-option-panel':process.argv[2]},dedupe:['react','react-dom']},
      build:{target:'esnext',outDir:process.argv[1],emptyOutDir:true,
        rollupOptions:{input:'tests/option-panel-parity.html'}}});"""
    with tempfile.TemporaryDirectory() as dist:
        subprocess.run(['node', '--input-type=module', '-e', build, dist,
                        str(reference.resolve() / 'web/src/OptionsPanel.tsx')], cwd=WEB, check=True)
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        url = f'http://127.0.0.1:{port}/tests/option-panel-parity.html'
        with process([sys.executable, '-m', 'http.server', str(port), '--bind', '127.0.0.1',
                      '--directory', dist]) as server:
            wait_until(lambda: urlopen(url, timeout=1).close(), server)
            flags = ['--no-sandbox'] if os.getuid() == 0 or os.getenv('CHROME_NO_SANDBOX') == '1' else []
            with browser_page(url, flags) as endpoint:
                checks = asyncio.run(outcome(endpoint))
                print(f'{checks} option ticket browser states matched V1')


if __name__ == '__main__':
    main()
