"""Analysis client polling, cache retention and executor admission."""
from contextlib import ExitStack
from concurrent.futures import ThreadPoolExecutor
from importlib.util import module_from_spec, spec_from_file_location
import json
import os
from pathlib import Path
from threading import Barrier, Event
import unittest
from unittest.mock import patch

from fastapi import HTTPException
from app import analysis_jobs


class QueuedExecutor:
    def __init__(self):
        self.queue = {}

    def submit(self, run, key, *args):
        self.queue[key] = (run, args)

    def complete(self, key):
        run, args = self.queue.pop(key)
        run(key, *args)


def replay(module):
    jobs = module.AnalysisJobs()
    jobs.executor.shutdown()
    jobs.executor = QueuedExecutor()
    now = [1000.0]
    history = []

    def denied(_):
        raise HTTPException(422, '无有效数据')

    def check(key):
        try:
            response = jobs.result(key)
        except HTTPException as error:
            item = (error.status_code, error.detail)
        else:
            item = (response.status_code, response.headers['cache-control'], json.loads(response.body))
        history.append(item)
        return item

    def submit(key, analyze=lambda value: value, on_done=None):
        with patch.object(module.secrets, 'token_urlsafe', return_value=key):
            try:
                result = jobs.submit(analyze, {'code': key}, on_done)
            except HTTPException as error:
                history.append((error.status_code, error.detail))
                return error.status_code
            history.append(result)
            return result['id']

    with patch.object(module, 'monotonic', side_effect=lambda: now[0]):
        assert submit('held') == 'held'
        assert submit('second', denied) == 'second'
        assert submit('full') == 429
        assert check('held') == (200, 'no-store', {'state':'running'})
        jobs.executor.complete('second')
        assert check('second')[2] == {'state':'failed','message':'无有效数据'}
        for i in range(70):
            key = 'done-'+str(i)
            submit(key, on_done=lambda ident, result: {'id':ident,'archived':result})
            jobs.executor.complete(key)
            assert check(key)[2]['result']['archived'] == {'code': key}
        assert check('held')[2]['state'] == 'running'
        assert check('second')[0] == 404
        assert check('done-6')[0] == 404
        assert check('done-7')[0] == 200
        now[0] = 1599.999
        assert check('done-69')[0] == 200
        now[0] = 1600
        assert check('done-69')[0] == 404
        assert submit('new') == 'new'
        assert check('held')[2]['state'] == 'running'
        jobs.executor.complete('held')
        now[0] = 2199.999
        assert check('held')[2]['result'] == {'code':'held'}
        now[0] = 2200
        assert check('held')[0] == 404
    return history


class AnalysisJobRegistryTests(unittest.TestCase):
    def test_retention_and_poll_contract(self):
        actual = replay(analysis_jobs)
        reference = os.getenv('NAS_MARKET_V1_REFERENCE')
        if reference:
            spec = spec_from_file_location('reference_analysis_jobs', Path(reference)/'app/analysis_jobs.py')
            legacy = module_from_spec(spec)
            spec.loader.exec_module(legacy)
            self.assertEqual(actual, replay(legacy))

    def test_concurrent_submitters_share_two_slots(self):
        jobs = analysis_jobs.AnalysisJobs()
        ready, release = Barrier(8), Event()
        def attempt(i):
            ready.wait(timeout=5)
            try:
                return jobs.submit(lambda _: release.wait(5), i)['id']
            except HTTPException as error:
                return error.status_code
        with ExitStack() as stack:
            stack.callback(jobs.executor.shutdown)
            stack.callback(release.set)
            with ThreadPoolExecutor(max_workers=8) as clients:
                result = list(clients.map(attempt, range(8)))
            self.assertEqual(result.count(429), 6)
            active = [key for key in result if isinstance(key, str)]
            self.assertEqual(len(set(active)), 2)
            for key in active:
                self.assertEqual(json.loads(jobs.result(key).body), {'state':'running'})

    def test_archive_failure_returns_pollable_error(self):
        jobs = analysis_jobs.AnalysisJobs()
        def archive(*_):
            raise RuntimeError('private exception detail')
        try:
            with self.assertLogs('app.analysis_jobs', level='ERROR'):
                key = jobs.submit(lambda _: {'bars': 5}, None, on_done=archive)['id']
                jobs.executor.shutdown(wait=True)
            response = jobs.result(key)
            self.assertEqual(json.loads(response.body), {'state':'failed','message':'分析服务暂时不可用，请重试'})
            self.assertEqual(response.headers['cache-control'], 'no-store')
        finally:
            jobs.executor.shutdown(wait=True)

    def test_executor_rejection_releases_reservation(self):
        jobs = analysis_jobs.AnalysisJobs()
        jobs.executor.shutdown()
        with patch.object(analysis_jobs.secrets, 'token_urlsafe', return_value='rejected'):
            with self.assertRaises(RuntimeError):
                jobs.submit(lambda body: body, None)
        with self.assertRaises(HTTPException) as missing:
            jobs.result('rejected')
        self.assertEqual(missing.exception.status_code, 404)
