"""Reproduce the local scanner baseline with synthetic daily candles."""

import argparse
import cProfile
from datetime import datetime, timedelta
import hashlib
import json
import math
from pathlib import Path
import platform
import random
import resource
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter
from unittest.mock import patch
from zoneinfo import ZoneInfo

from app import main as market
from app import indicators, scan_engine
from app.scan_calendar import annotate


PERIOD = '1d'
ET = ZoneInfo('America/New_York')
PLAN = {
    'periods': [PERIOD],
    'live': False,
    'lookback': 20,
    'join': 'all',
    'rules': [
        {'left': {'name': 'PRICE', 'line': 'close'}, 'op': 'cross_above',
         'right': {'name': 'SMA', 'line': 'main', 'params': {'period': 50}}},
        {'left': {'name': 'MACD', 'line': 'hist'}, 'op': 'gt',
         'right': {'name': 'NUMBER', 'value': 0}},
        {'left': {'name': 'PRICE', 'line': 'volume'}, 'op': 'gt',
         'right': {'name': 'VOLUME', 'line': 'average', 'params': {'period': 20}}},
    ],
}


def fixture(symbol_count, bar_count):
    day = datetime(2025, 1, 2, tzinfo=ET)
    timestamps = []
    calendar = {}
    while len(timestamps) < bar_count:
        if day.weekday() < 5:
            timestamps.append(int(day.timestamp()))
            calendar[day.date().isoformat()] = 'WHOLE'
        day += timedelta(days=1)

    rng = random.Random(20261105)
    rows = {}
    for symbol_index in range(symbol_count):
        symbol = f'US.BENCH{symbol_index}'
        bars = []
        for i, stamp in enumerate(timestamps):
            close = 80 + symbol_index % 40 + i * 0.02 + 6 * math.sin(i / 12 + symbol_index)
            close += rng.uniform(-0.15, 0.15)
            volume = rng.randint(10000, 70000)
            bars.append(dict(time=stamp, open=close - 0.1, high=close + 1, low=close - 1,
                             close=close, volume=volume, turnover=close * volume))
        rows[symbol] = bars
    return rows, calendar, int(day.timestamp())


def measure(operation, repeats):
    operation()
    elapsed = []
    for _ in range(repeats):
        start = perf_counter()
        operation()
        elapsed.append((perf_counter() - start) * 1000)
    return {'median_ms': round(median(elapsed), 3), 'min_ms': round(min(elapsed), 3)}


def bars_digest(series):
    digest = hashlib.sha256()
    for symbol, bars in series.items():
        digest.update(json.dumps([symbol, bars], sort_keys=True).encode())
    return digest.hexdigest()


def benchmark(args):
    rows, calendar, confirmed_at = fixture(args.symbols, args.bars)
    start = min(bars[0]['time'] for bars in rows.values())
    days = max(1, (datetime.now(ET) - datetime.fromtimestamp(start, ET)).days + 2)
    for symbol, bars in rows.items():
        market.save_bars((symbol, PERIOD, 'regular'), bars)

    def read(symbol):
        return market.read_scan_bars((symbol, PERIOD, 'regular'), days, args.bars)

    def prepare(symbol, bars):
        return annotate(bars, symbol, PERIOD, calendar, now=confirmed_at)

    def scan(bars):
        return scan_engine.evaluate({PERIOD: bars}, PLAN, PERIOD, strict=True)

    def cached_workflow():
        for symbol in rows:
            scan(prepare(symbol, read(symbol)))

    start = perf_counter()
    cached_workflow()
    first_cached_workflow_ms = round((perf_counter() - start) * 1000, 3)

    cached = {symbol: read(symbol) for symbol in rows}
    if any(len(bars) != args.bars for bars in cached.values()):
        raise RuntimeError('SQLite fixture read returned an incomplete series')
    annotated = {symbol: prepare(symbol, bars) for symbol, bars in cached.items()}
    first = next(iter(annotated.values()))
    results = {symbol: scan(bars) for symbol, bars in annotated.items()}
    hits = [sum(row['match'] for row in result) for result in results.values()]
    digest = hashlib.sha256(json.dumps(results, sort_keys=True).encode()).hexdigest()

    def batch_scan():
        for bars in annotated.values():
            scan(bars)

    metrics = {
        'single_sma50': measure(
            lambda: indicators.calculate(first, 'SMA', {'period': 50}), args.repeats),
        'single_cached_history': measure(lambda: read(next(iter(rows))), args.repeats),
        'batch_sqlite_read_and_decode': measure(lambda: [read(symbol) for symbol in rows], args.repeats),
        'batch_calendar_annotation': measure(
            lambda: [prepare(symbol, bars) for symbol, bars in cached.items()], args.repeats),
        'batch_scan': measure(batch_scan, args.repeats),
        'batch_cached_workflow': measure(cached_workflow, args.repeats),
    }
    return {
        'python': platform.python_version(),
        'platform': platform.machine(),
        'symbols': args.symbols,
        'bars_per_symbol': args.bars,
        'repeats': args.repeats,
        'sma_backend': 'rust' if indicators._native_sma is not None else 'python',
        'comparison_backend': 'rust' if scan_engine._native_compare is not None else 'python',
        'matching_symbols': sum(count > 0 for count in hits),
        'matching_decisions': sum(hits),
        'cached_bars_sha256': bars_digest(cached),
        'annotated_bars_sha256': bars_digest(annotated),
        'scan_results_sha256': digest,
        'first_cached_workflow_ms': first_cached_workflow_ms,
        'process_peak_mib': round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1),
        'metrics': metrics,
        'opend': 'not exercised (synthetic fixture and local SQLite)',
    }, batch_scan


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--symbols', type=int, default=128)
    parser.add_argument('--bars', type=int, default=512)
    parser.add_argument('--repeats', type=int, default=7)
    parser.add_argument('--profile', action='store_true', help='Profile a separate in-memory scan')
    args = parser.parse_args()
    if args.symbols < 1 or args.bars < 70 or args.repeats < 1:
        parser.error('need at least one symbol, 70 bars, and one repetition')

    with TemporaryDirectory(prefix='nasmarket-bench-') as tmp:
        with patch.object(market, 'DB', str(Path(tmp) / 'market.sqlite3')):
            market.init_db()
            report, batch_scan = benchmark(args)
            print(json.dumps(report, indent=2))
            if args.profile:
                cProfile.runctx('batch_scan()', globals(), locals(), sort='cumulative')


if __name__ == '__main__':
    main()
