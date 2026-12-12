import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


class LauncherTests(unittest.TestCase):
    def test_default_launch_replaces_process_with_rust(self):
        from app.launch import run
        with patch('app.launch.Path.is_file', return_value=False), \
             patch('app.launch.shutil.which', return_value='/usr/local/bin/nas-market-run'), \
             patch('app.launch.os.execv', side_effect=SystemExit) as execute:
            with self.assertRaises(SystemExit):
                run()
        execute.assert_called_once_with('/usr/local/bin/nas-market-run',
                                        ['/usr/local/bin/nas-market-run', 'combined'])

    def test_missing_rust_binary_never_exposes_workers(self):
        from app.launch import run
        with patch('app.launch.Path.is_file', return_value=False), \
             patch('app.launch.shutil.which', return_value=None):
            with self.assertRaisesRegex(SystemExit, 'Build the Rust launcher'):
                run()

    def test_failed_service_stops_its_sibling(self):
        with tempfile.TemporaryDirectory() as folder:
            stopped=Path(folder)/'stopped'
            child='import signal,time,pathlib; signal.signal(signal.SIGTERM,lambda *a:(pathlib.Path('+repr(str(stopped))+').write_text("stopped"),exit(0))); time.sleep(10)'
            script='from app.launch import run; import sys; sys.exit(run('+repr([
                [sys.executable,'-c',child],
                [sys.executable,'-c','import time; time.sleep(.5); raise SystemExit(7)']
            ])+',shutdown_timeout=1))'
            result=subprocess.run([sys.executable,'-c',script],timeout=8,capture_output=True)
            self.assertEqual(result.returncode,7,result.stderr.decode(errors='replace'))
            if os.name!='nt':self.assertTrue(stopped.exists())
