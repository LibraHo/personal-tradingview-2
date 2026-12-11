"""Replay public scan control operations against the frozen V1 service or the Python reference."""
import asyncio
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


async def replay(database):
    from app import main
    from app.scan_service import JobConflict
    main.DB = database
    main.init_db()
    service = main.scan_service
    service.init()
    scheduled = []
    service.queue_job = lambda ident, monitor: scheduled.append(ident)
    output = []
    for state in ('queued', 'running', 'pausing', 'paused', 'cancelling', 'cancelled',
                  'completed', 'partial', 'failed', 'interrupted', 'legacy'):
        for action in ('pause', 'resume', 'cancel', 'unknown'):
            scheduled.clear()
            ident = state + '-' + action
            job = dict(id=ident, status=state, phase='original', results=[], failures=[], controls=[],
                       queued_at=4, finished=7, error='original error', done=0, total=1, created=2)
            with patch('time.time', return_value=10.5):
                service.put('jobs', job)
                try:
                    response = await service.control(ident, action)
                except (JobConflict, ValueError) as exc:
                    response = [type(exc).__name__, str(exc)]
                output.append([response, service.get('jobs', ident), list(scheduled)])
    return output


class ScanControlParity(unittest.TestCase):
    def test_all_statuses_against_reference(self):
        from app import native_cache
        if not native_cache.job_command:
            self.skipTest('native scan controls disabled')
        root = Path(__file__).resolve().parents[1]
        def run(directory, use_rust):
            env = dict(os.environ, NAS_MARKET_RUST_JOBS=str(use_rust),
                       MARKET_DATA_PROVIDER='disabled', BROKER_PROVIDER='disabled',
                       PYTHONPATH=os.pathsep.join((str(directory), os.getenv('PYTHONPATH', ''))))
            with tempfile.TemporaryDirectory() as work:
                blob = subprocess.check_output([sys.executable, str(Path(__file__).resolve()),
                                                str(Path(work) / 'market.sqlite3')], env=env, cwd=directory)
            return json.loads(blob)
        expected = run(os.getenv('NAS_MARKET_V1_REFERENCE', root), 0)
        actual = run(root, 1)
        self.assertEqual(len(actual), 44)
        for i, (old, new) in enumerate(zip(expected, actual)):
            with self.subTest(case=i):
                self.assertEqual(new, old)


if __name__ == '__main__':
    print(json.dumps(asyncio.run(replay(sys.argv[1])), allow_nan=False))
