"""Short-lived results for chart clients behind reverse proxies."""
from concurrent.futures import ThreadPoolExecutor
import logging
import secrets
from threading import Lock
from time import monotonic

from fastapi import HTTPException
from fastapi.responses import JSONResponse


try:
    from nasmarket_scan_native import AnalysisRegistry
except ImportError:
    # Source-only development environments can run without the packaged native extension.
    class AnalysisRegistry:
        def __init__(self):
            self.records = {}

        def reserve(self, key, now):
            self.records = {k: v for k, v in self.records.items() if v[0] > now}
            if sum(value is None for _, value in self.records.values()) >= 2:
                return False
            if len(self.records) >= 64:
                oldest = next(k for k, (_, value) in self.records.items() if value is not None)
                del self.records[oldest]
            self.records[key] = (float('inf'), None)
            return True

        def discard(self, key):
            self.records.pop(key, None)

        def finish(self, key, now, result):
            self.records[key] = (now + 600, result)

        def read(self, key, now):
            record = self.records.get(key)
            if record and record[0] > now:
                return {'state': 'running'} if record[1] is None else dict(record[1])
            return None


class AnalysisJobs:
    def __init__(self):
        self.executor = ThreadPoolExecutor(max_workers=2, thread_name_prefix='chart-analysis')
        self.lock = Lock()
        self.registry = AnalysisRegistry()

    def submit(self, analyze, body, on_done=None):
        with self.lock:
            key = secrets.token_urlsafe(24)
            if not self.registry.reserve(key, monotonic()):
                raise HTTPException(429, '已有两个分析正在进行，请稍后再试')
            try:
                self.executor.submit(self._run, key, analyze, body, on_done)
            except Exception:
                self.registry.discard(key)
                raise
        return {'id': key}

    def _run(self, key, analyze, body, on_done):
        try:
            report = analyze(body)
            result = {'state':'done', 'result':on_done(key, report) if on_done else report}
        except HTTPException as exc:
            result = {'state':'failed', 'message':str(exc.detail)}
        except Exception:
            logging.getLogger(__name__).exception('Market analysis failed')
            result = {'state':'failed', 'message':'分析服务暂时不可用，请重试'}
        with self.lock:
            self.registry.finish(key, monotonic(), result)

    def result(self, key):
        with self.lock:
            data = self.registry.read(key, monotonic())
        if data is None:
            raise HTTPException(404, '本次分析已过期，请重新分析')
        return JSONResponse(data, headers={'Cache-Control':'no-store'})
