"""Short-lived results for chart clients behind reverse proxies."""
from concurrent.futures import ThreadPoolExecutor
import logging
import secrets
import sys
from threading import Lock
from time import monotonic

from fastapi import HTTPException
from fastapi.responses import JSONResponse


from nasmarket_scan_native import AnalysisRegistry, analysis_submit, analysis_run, analysis_poll

_host = sys.modules[__name__]


class AnalysisJobs:
    def __init__(self):
        self.executor = ThreadPoolExecutor(max_workers=2, thread_name_prefix='chart-analysis')
        self.lock = Lock()
        self.registry = AnalysisRegistry()

    def submit(self, analyze, body, on_done=None):
        return analysis_submit(self, _host, analyze, body, on_done)

    def _run(self, key, analyze, body, on_done):
        return analysis_run(self, _host, key, analyze, body, on_done)

    def result(self, key):
        return analysis_poll(self, _host, key)
