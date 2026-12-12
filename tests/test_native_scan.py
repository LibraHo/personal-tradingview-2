from contextlib import asynccontextmanager
import importlib.util
import math
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from fastapi import FastAPI
from fastapi.testclient import TestClient

from app import indicators, scan_engine
from app.scan_api import install
from app.scan_calendar import annotate
from app.scan_service import ScanService

try:
    from nasmarket_scan_native import compare_series
except ImportError:
    compare_series = None


@unittest.skipUnless(compare_series is not None, 'optional Rust comparison extension')
class NativeComparisonTests(unittest.TestCase):
    def frozen(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:self.skipTest('requires frozen scanner')
        spec=importlib.util.spec_from_file_location('app._native_scan_reference',Path(root)/'app/scan_engine.py')
        module=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_macd_full_precision_and_noncanonical_inputs(self):
        from nasmarket_scan_native import macd
        from app import indicator_math
        for closes in ([], [-0.0], [-0., 0., 1e-250, 1., -1.],
                       [100+i/7+math.sin(i)*10 for i in range(512)]):
            bars = [dict(close=c, high=c+1, low=c-1, volume=10.) for c in closes]
            for fast, slow, signal in [(12,26,9), (1,1,1), (50,2,2000)]:
                params = dict(fast=fast, slow=slow, signal=signal)
                with patch.object(indicators, 'native_macd', None), patch.object(indicator_math, '_native_smooth', None):
                    reference = indicators.calculate(bars, 'MACD', params)
                with patch.object(indicators, 'native_macd', macd), patch.object(indicators, 'ema', side_effect=AssertionError):
                    actual = indicators.calculate(bars, 'MACD', params)
                for k, expected in reference.items():
                    self.assertEqual([x.hex() for x in actual[k]], [x.hex() for x in expected])
        for series in ([None], [10**80], [math.nan]):
            self.assertIsNone(macd(series, 12, 26, 9))

    def test_all_operators_match_python_with_gaps_and_numeric_boundaries(self):
        values = [None, -1.0, 0, 1, math.nextafter(1., math.inf), 1.0, 2**53, math.inf, math.nan]
        pairs = [(left, right) for left in values for right in values]
        # Include every combination of previous and current pairs.
        sequence = [pair for previous in pairs for current in pairs for pair in (previous, current)]
        left, right = map(list, zip(*sequence))
        legacy=self.frozen()
        for operator in sorted(scan_engine.OPS):
            with self.subTest(operator=operator):
                expected = [legacy.compare(left, right, operator, i) for i in range(len(left))]
                self.assertEqual(compare_series(left, right, operator), expected)

    def test_non_list_operands_preserve_scalar_comparisons(self):
        class PriceList(list):
            def __getitem__(self, index):
                return super().__getitem__(index) * 2
        with patch.object(scan_engine, '_native_compare', side_effect=AssertionError):
            self.assertEqual(scan_engine.compare_series((1, None, 3), (2, 2, 2), 'gt'), [False, None, True])
            self.assertEqual(scan_engine.compare_series(PriceList([1, 2]), [2, 3], 'gt'), [False, True])

    def test_exact_python_fallback_for_large_integers_and_numeric_subclasses(self):
        class CustomPrice(float):
            pass

        with patch.object(scan_engine, '_native_compare', wraps=compare_series) as native:
            self.assertEqual(scan_engine.compare_series([2**53+1], [float(2**53)], 'gt'), [True])
            self.assertEqual(scan_engine.compare_series([CustomPrice(1)], [1], 'eq'), [True])
            self.assertEqual(native.call_count, 2)
        self.assertIsNone(compare_series([True], [1], 'eq'))
        self.assertIsNone(compare_series([1], [], 'eq'))

    @unittest.skipUnless(
        sys.implementation.name == 'cpython' and sys.version_info[:2] in ((3, 11), (3, 12)),
        'SMA test requires CPython 3.11 or 3.12',
    )
    def test_read_only_scan_jobs_return_identical_api_results(self):
        from nasmarket_scan_native import sma, macd
        from app import main as market, scan_service
        legacy=self.frozen()
        from scripts.benchmark_scanner import PERIOD, PLAN, fixture

        rows, calendar, confirmed_at = fixture(16, 512)
        service = ScanService(SimpleNamespace(connect_db=market.connect_db), None)

        async def load_cached(symbol, period, **options):
            bars = market.read_scan_bars((symbol, period, 'regular'), 3650, 512)
            return annotate(bars, symbol, period, calendar, now=confirmed_at)

        @asynccontextmanager
        async def lifespan(app):
            yield
            await service.stop()

        app = FastAPI(lifespan=lifespan)
        install(app, service)

        def run_job(client, endpoint):
            pending = client.post(endpoint, json={'force': True}).raise_for_status().json()
            deadline = monotonic() + 10
            while monotonic() < deadline:
                job = client.get('/api/scanner/jobs/' + pending['id']).raise_for_status().json()
                if job['complete']:
                    self.assertEqual(job['status'], 'completed', job.get('failures'))
                    self.assertEqual((job['done'], job['total']), (len(rows), len(rows)))
                    return job
                sleep(0.01)
            self.fail('scanner job did not finish')

        with TemporaryDirectory() as workdir:
            with patch.object(market, 'DB', str(Path(workdir) / 'market.sqlite3')):
                market.init_db()
                service.init()
                for symbol, bars in rows.items():
                    market.save_bars((symbol, PERIOD, 'regular'), bars)
                bars_query = 'SELECT * FROM bars ORDER BY scope, symbol, period, mode, time'
                with market.connect_db() as db:
                    before_bars = db.execute(bars_query).fetchall()
                self.assertEqual(len(before_bars), 16 * 512)

                with patch.object(service, 'load', side_effect=load_cached), TestClient(app) as client:
                    plan = {**PLAN, 'scope': {'kind': 'symbols', 'market': 'US', 'symbols': list(rows)}}
                    saved = client.post('/api/scanner/plans', json=plan).raise_for_status().json()
                    endpoint = '/api/scanner/plans/' + saved['id'] + '/run'
                    with (
                        patch.object(indicators, '_native_sma', None),
                        patch.object(indicators, 'native_macd', None),
                        patch.object(scan_service, 'evaluate', legacy.evaluate),
                    ):
                        python_job = run_job(client, endpoint)
                    with (
                        patch.object(indicators, '_native_sma', wraps=sma) as rust_sma,
                        patch.object(indicators, 'native_macd', wraps=macd) as rust_macd,
                        patch.object(scan_engine, '_native_compare', wraps=compare_series) as rust_compare,
                    ):
                        rust_job = run_job(client, endpoint)

                with market.connect_db() as db:
                    self.assertEqual(db.execute('SELECT count(*) FROM scan_events').fetchone()[0], 0)
                    self.assertEqual(db.execute(bars_query).fetchall(), before_bars)

        self.assertNotEqual(python_job['id'], rust_job['id'])
        self.assertTrue(any(row['match'] for row in rust_job['results']))
        # Only the wall-clock observation time should vary between manual jobs.
        def results(job):
            return [{k: v for k, v in row.items() if k != 'detected_at'} for row in job['results']]
        self.assertEqual(results(python_job), results(rust_job))
        self.assertEqual(rust_macd.call_count, len(rows))
        self.assertEqual(rust_sma.call_count, 2 * len(rows))
        self.assertEqual(rust_compare.call_count, 3 * len(rows))
