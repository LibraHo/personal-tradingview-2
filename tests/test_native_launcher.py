"""Exercise the production launcher with stand-ins for the two ASGI workers."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time
import unittest

BINARY = Path(__file__).resolve().parents[1]/'native/launcher/target/release/nas-market-run'


@unittest.skipUnless(BINARY.is_file(), 'build native/launcher to run the process-level checks')
class NativeLauncherTests(unittest.TestCase):
    def run_fixture(self, mode, outcome):
        from app.launch import commands
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            shim = base/'python3'
            shim.write_text('#!'+sys.executable+'\n'+"""
import json, os, signal, sys, time
from pathlib import Path
role=sys.argv[3]
root=Path(os.environ['FIXTURE_ROOT'])
def stop(*args):
    (root/(role+'.stopped')).touch()
    sys.exit(0)
signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
(root/(role+'.args')).write_text(json.dumps(sys.argv[1:]))
(root/(role+'.ready')).touch()
while not (root/(role+'.exit')).exists():
    time.sleep(.01)
sys.exit(int((root/(role+'.exit')).read_text()))
""")
            shim.chmod(0o755)
            env={**os.environ,'FIXTURE_ROOT':folder,'PATH':folder+os.pathsep+os.environ['PATH'],
                 'TRADING_TLS_KEY':'/fixture/key with spaces.pem','TRADING_TLS_CERT':'/fixture/cert.pem'}
            with subprocess.Popen([BINARY,mode],env=env) as child:
                try:
                    roles = ('chart',) if mode=='chart' else ('chart','trade')
                    deadline=time.monotonic()+5
                    while not all((base/(role+'.ready')).exists() for role in roles):
                        if child.poll() is not None or time.monotonic()>deadline:
                            self.fail('services did not start')
                        time.sleep(.02)
                    from unittest.mock import patch
                    with patch.dict(os.environ, env):
                        for role, expected in zip(roles, commands()):
                            self.assertEqual(json.loads((base/(role+'.args')).read_text()),expected[1:])
                    if isinstance(outcome,int) and not isinstance(outcome,signal.Signals):
                        (base/(roles[-1]+'.exit')).write_text(str(outcome))
                    else:
                        child.send_signal(outcome)
                    code=child.wait(timeout=5)
                    return code, [r for r in roles if (base/(r+'.stopped')).exists()]
                finally:
                    if child.poll() is None:
                        child.terminate()
                        child.wait(timeout=5)

    def test_combined_matches_arguments_signals_and_exit_status(self):
        for sig in (signal.SIGINT, signal.SIGTERM):
            self.assertEqual(self.run_fixture('combined',sig),(0,['chart','trade']))
        self.assertEqual(self.run_fixture('combined',7),(7,['chart']))
        self.assertEqual(self.run_fixture('combined',0),(1,['chart']))

    def test_chart_mode_returns_worker_status_and_forwards_shutdown(self):
        self.assertEqual(self.run_fixture('chart',0),(0,[]))
        self.assertEqual(self.run_fixture('chart',7),(7,[]))
        self.assertEqual(self.run_fixture('chart',signal.SIGTERM),(0,['chart']))
