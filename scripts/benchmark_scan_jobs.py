"""Compare completed manual scanner jobs across V1 and V2 on one SQLite snapshot."""
import argparse
from contextlib import contextmanager, ExitStack
from datetime import datetime, timedelta
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import resource
import shutil
import socket
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = Path(__file__).resolve()


SESSION_MODES = {'sessions', 'prior-batch', 'prior-macd', 'prior-journal', 'per-call-journal', 'prior-lifecycle', 'prior-decisions'}
SQLITE_MODES = {'inprocess', *SESSION_MODES}
NATIVE_MODES = {'reader', 'native', *SQLITE_MODES}
JOURNAL_MODES = {'sessions', 'prior-batch', 'prior-macd', 'per-call-journal', 'prior-lifecycle', 'prior-decisions'}


class ReferenceBatch:
    """V1 batch planning and evidence projection for the isolated comparison worker."""
    def __init__(self, plan, overrides, results):
        self.plan = plan
        self.overrides = overrides
        self.completed = {(r['symbol'], r['period']) for r in results}
        self.dependencies = [r['period'] for r in plan['rules'] if r.get('period')]

    def total(self, targets):
        return sum(len(self.overrides.get(t['symbol'], self.plan['periods'])) for t in targets)

    def work(self, symbol):
        remaining = [p for p in self.overrides.get(symbol, self.plan['periods']) if (symbol,p) not in self.completed]
        return remaining, list(dict.fromkeys(remaining + self.dependencies))

    def check_inputs(self, period, errors):
        required = {period, *self.dependencies}
        failures = [key + ': ' + value for key,value in errors.items() if key in required]
        if failures:
            raise ValueError('; '.join(failures))

    def project(self, row, values, data, period, clock):
        required = {period, *self.dependencies}
        found = [v for v in values[-self.plan.get('lookback',1):] if v['match']]
        chosen = (found[-1] if found else values[-1]) if values else {
            'match':False, 'valid':False, 'checks':[], 'note':'所选时段尚无符合时间要求的 K 线'}
        providers = sorted({bar['provider'] for k in required for bar in data[k] if bar.get('provider')})
        last = data[period][-1]
        row.update(chosen, status='matched' if chosen['match'] else 'unmatched',
                   source=last.get('provider','nas_cache'), bar_providers=providers,
                   adjustment=last.get('adjustment'), data_time=last['time'], detected_at=clock())
        return min(getattr(data[k],'valid_until',int(clock()//60)*60+60) for k in required)


def seed(directory, symbols, bars, period):
    from benchmark_scanner import fixture, ET, PLAN
    from app import main as market

    rows, calendar, observed = fixture(symbols, bars)
    source_period = period
    rules = list(PLAN['rules'])
    if period in ('120m', '240m'):
        source_period = '60m'
        # Coarser candles need a sustained price condition for a mix of hits and misses.
        rules[0] = {**rules[0], 'op':'gt'}
        # Use the same OHLCV samples, assigning each an OpenD regular-session hour.
        sessions = sorted(calendar)
        calendar = {day: 'WHOLE' for day in sessions[:(bars + 6) // 7]}
        times = [(datetime.fromisoformat(day).replace(tzinfo=ET, hour=9, minute=30)
                  + timedelta(hours=hour)).timestamp() for day in calendar for hour in range(7)][:bars]
        for candles in rows.values():
            for bar, stamp in zip(candles, times, strict=True):
                bar['time'] = int(stamp)
        last = datetime.fromtimestamp(times[-1], ET)
        observed = int(min(last + timedelta(hours=1), last.replace(hour=16, minute=0)).timestamp()) + 180
    market.init_db()
    market.scan_service.init()
    with patch.object(time, 'time', lambda: observed):
        for symbol, candles in rows.items():
            key = symbol, source_period, 'regular'
            for bar in candles[-8:]:
                bar['observed_at'] = observed
            market.save_bars(key, candles)
            market.save_sync_state(key, 3650)
    plan = market.scan_service.plan({**PLAN, 'rules':rules, 'periods':[period], 'scope': {'kind': 'symbols', 'market': 'US', 'symbols': list(rows)}})
    with market.connect_db() as db, sqlite3.connect(directory / 'snapshot.db') as dest:
        db.backup(dest)
    (directory / 'fixture.json').write_text(json.dumps(dict(plan=plan['id'], symbols=list(rows),
                                                           calendar=calendar, observed=observed, period=period)))


@contextmanager
def reader_process(binary):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    os.environ['NAS_MARKET_CACHE_PORT'] = str(port)
    proc = subprocess.Popen([binary], stderr=sys.stderr, stdout=sys.stderr)
    try:
        for _ in range(100):
            if proc.poll() is not None:
                raise RuntimeError('Rust cache exited during startup')
            try:
                with socket.create_connection(('127.0.0.1', port), timeout=.2):
                    break
            except OSError:
                time.sleep(.05)
        else:
            raise TimeoutError('Rust cache startup')
        yield
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def run_job(directory, mode, reader, verify):
    from fastapi.testclient import TestClient
    from app import indicators, main as market, scan_engine

    native = mode in NATIVE_MODES
    for backend in (getattr(indicators, '_native_sma', None), getattr(scan_engine, '_native_compare', None)):
        if bool(backend) != native:
            raise RuntimeError(f'Unexpected scan backend for {mode}')
    if native and not getattr(indicators, 'native_macd', None):
        raise RuntimeError(f'missing Rust MACD for {mode}')
    fixture = json.loads((directory / 'fixture.json').read_text())
    observed = fixture['observed']
    decisions = hashlib.sha256()
    decision_count = 0

    class FixtureDatetime(datetime):
        @classmethod
        def now(cls, tz=None):
            return cls.fromtimestamp(observed, tz)

    # Only external calendar data and the market clock are supplied by the fixture.
    # Avoid application lifespan tasks (OpenD subscriptions and monitor scheduling).
    with ExitStack() as stack:
        stack.enter_context(patch.object(time, 'time', lambda: observed))
        stack.enter_context(patch.object(market, 'datetime', FixtureDatetime))
        stack.enter_context(patch.object(market.scan_service.calendar, 'days', lambda symbol: fixture['calendar']))
        if fixture['period'] in ('120m','240m'):
            from app import scan_service
            # Only select the OpenD aggregation rules. Prices come from the isolated
            # SQLite fixture. Any request to a live history provider fails the run.
            select_feed = scan_service.select_feed
            def select_source(feed, market_id, feature):
                if feature == 'history' and market_id.startswith('US.'):
                    return SimpleNamespace(provider=SimpleNamespace(source_id='opend'))
                return select_feed(feed, market_id, feature)
            stack.enter_context(patch.object(scan_service, 'select_feed', select_source))
            stack.enter_context(patch.object(market, 'scan_tail', side_effect=AssertionError('unexpected live history read')))
        if mode in SQLITE_MODES:
            if market.native_cache.read_local is None:
                raise RuntimeError('missing in-process Rust SQLite reader')
            if hasattr(market.native_cache, 'adapted_history_rows'):
                stack.enter_context(patch.object(market.native_cache, 'adapted_history_rows', side_effect=AssertionError('unexpected SQLite adapter')))
            else:
                stack.enter_context(patch.object(market, '_python_history_rows', side_effect=AssertionError('unexpected sqlite3 fallback')))
        if mode in SESSION_MODES:
            from app import scan_service
            if mode == 'prior-batch':
                stack.enter_context(patch.object(scan_service, '_native_batch', ReferenceBatch))
            elif scan_service._native_batch is None:
                raise RuntimeError('missing Rust batch planning')
        if mode in ('python','prior-decisions') and hasattr(scan_engine, 'scan_evaluate'):
            from app import scan_service
            path = Path(os.environ['SCAN_REFERENCE_SOURCE']) / 'app/scan_engine.py'
            if path.parent.parent.resolve() == ROOT and hasattr(scan_engine, 'scan_evaluate'):
                frozen = os.getenv('NAS_MARKET_V1_TRADE_REFERENCE') or os.getenv('NAS_MARKET_V1_REFERENCE')
                path = Path(frozen) / 'app/scan_engine.py' if frozen else None
            if path is not None:
                spec = importlib.util.spec_from_file_location('app._bench_scan_reference', path)
                reference = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(reference)
                stack.enter_context(patch.object(scan_service, 'evaluate', reference.evaluate))
            elif mode == 'prior-decisions':
                raise ValueError('Pass --v1 with the original scanner for a prior decision comparison')
        elif mode == 'prior-decisions':
            stack.enter_context(patch.object(scan_engine, '_native_scan_rules', None))
        if mode == 'prior-lifecycle':
            stack.enter_context(patch.multiple(market.native_cache, save_job_checkpoint=None, job_control_state=None,
                                               job_command=None, job_queue_rows=None))
        if mode == 'per-call-journal':
            stack.enter_context(patch.object(market.native_cache, 'job_session', None))
        if mode == 'prior-macd':
            stack.enter_context(patch.object(indicators, 'native_macd', None))
        if mode in SESSION_MODES:
            if not (getattr(market.scan_calendar, 'market_annotate', None) or getattr(market.scan_calendar, '_native_annotate', None)) or market.scan_calendar.native_session_fields is None:
                raise RuntimeError('missing Rust session routines')
            if hasattr(market.scan_calendar, '_annotate_python'):
                stack.enter_context(patch.object(market.scan_calendar, '_annotate_python', side_effect=AssertionError('unexpected calendar fallback')))
            if hasattr(market, '_python_session_fields'):
                stack.enter_context(patch.object(market, '_python_session_fields', side_effect=AssertionError('unexpected timezone fallback')))
        if mode == 'reader':
            stack.enter_context(reader_process(reader))
            stack.enter_context(patch.object(market.native_cache, 'PORT', os.environ['NAS_MARKET_CACHE_PORT']))
            stack.enter_context(patch.object(market, '_read_cached_bars', side_effect=AssertionError('unexpected fallback')))
        from fastapi import FastAPI
        from app.scan_api import install
        check_history_session = verify and os.environ.get('VERIFY_SCAN_HISTORY_SESSION') == '1'
        if check_history_session:
            history_reads = stack.enter_context(patch.object(market.native_cache, 'read_local', wraps=market.native_cache.read_local))
        if verify:
            if mode in JOURNAL_MODES:
                journal = market.native_cache
                if not journal.save_job_progress or not journal.read_job:
                    raise RuntimeError('missing Rust job journal')
                if mode != 'prior-lifecycle':
                    checkpoints = stack.enter_context(patch.object(journal, 'save_job_checkpoint', wraps=journal.save_job_checkpoint))
                    controls = stack.enter_context(patch.object(journal, 'job_control_state', wraps=journal.job_control_state))
                stored = stack.enter_context(patch.object(journal, 'save_job_progress', wraps=journal.save_job_progress))
                restored = stack.enter_context(patch.object(journal, 'read_job', wraps=journal.read_job))
            from app import scan_service
            evaluate = scan_service.evaluate

            def record_decisions(data, plan, period, *args, **kwargs):
                nonlocal decision_count
                result = evaluate(data, plan, period, *args, **kwargs)
                if len(result) != plan['lookback']:
                    raise ValueError('incomplete decision window')
                decisions.update(json.dumps(result, sort_keys=True, allow_nan=False).encode())
                decision_count += len(result)
                return result

            stack.enter_context(patch.object(scan_service, 'evaluate', record_decisions))
        api = FastAPI()
        install(api, market.scan_service)
        client = stack.enter_context(TestClient(api))
        start = time.perf_counter()
        job = client.post('/api/scanner/plans/' + fixture['plan'] + '/run', json={'force': True}).raise_for_status().json()
        while not job['complete']:
            if time.perf_counter() - start > 120:
                raise TimeoutError(job['id'])
            time.sleep(.025)
            job = client.get('/api/scanner/jobs/' + job['id']).raise_for_status().json()
        elapsed = time.perf_counter() - start
        if verify and mode in JOURNAL_MODES:
            if mode != 'prior-lifecycle' and (not checkpoints.called or controls.call_count < len(fixture['symbols'])):
                raise RuntimeError('missing native checkpoints or per-symbol control reads')
            reused = any(call.args[-1] is not None for call in stored.call_args_list)
            if (stored.call_count < len(fixture['symbols']) or not restored.called
                    or reused != (mode != 'per-call-journal')):
                raise RuntimeError('incomplete scan journal coverage')
        if job['status'] != 'completed' or job['failures']:
            raise RuntimeError(str(job['failures'][:1]) or job['status'])
        if check_history_session:
            symbols = {call.args[2][0] for call in history_reads.call_args_list if call.kwargs.get('session') is not None}
            if symbols != set(fixture['symbols']):
                raise RuntimeError('some symbols did not use the runner history session')
        results = job['results']
        if sorted(r['symbol'] for r in results) != sorted(fixture['symbols']):
            raise RuntimeError('missing or duplicated symbols')
        hits = sum(r['match'] for r in results)
        if not hits or not all(r['checks'] for r in results):
            raise RuntimeError('expected hits and indicator evidence')
        return dict(seconds=elapsed, hits=hits, results=results,
                    python_peak_mib=round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024, 1),
                    decisions=[decision_count, decisions.hexdigest()] if verify else None)


def compare(args, directory):
    database = directory / 'run.db'
    env = dict(os.environ, DB_PATH=str(database), MARKET_DATA_PROVIDER='disabled',
               MARKET_DATA_ADJUSTMENT='none', BROKER_PROVIDER='disabled', MARKET_DATA_ROUTES='{}')
    env.pop('NAS_MARKET_CACHE_PORT', None)

    def invoke(mode, source, verify=False):
        active = '1' if mode in NATIVE_MODES else '0'
        return subprocess.check_output(
            [sys.executable, str(SCRIPT), '--worker', mode, '--directory', str(directory),
             '--symbols', str(args.symbols), '--bars', str(args.bars), '--period', args.period,
             *(['--reader', str(args.reader)] if args.reader else []),
             *(['--verify'] if verify else [])],
            cwd=directory, env={**env, 'PYTHONPATH': str(source),
                                'VERIFY_SCAN_HISTORY_SESSION': '1' if source == ROOT and mode == 'sessions' else '0',
                                'SCAN_REFERENCE_SOURCE':str(args.v1.resolve()), 'NAS_MARKET_RUST_SMA': active,
                                'NAS_MARKET_RUST_COMPARE': active,
                                'NAS_MARKET_RUST_JOBS': '1' if mode in JOURNAL_MODES else '0',
                                'NAS_MARKET_RUST_HISTORY': '1' if mode in SQLITE_MODES else '0',
                                'NAS_MARKET_RUST_SESSIONS': '1' if mode in SESSION_MODES else '0'}, text=True)

    invoke('seed', ROOT)
    modes = ['v1', 'python', 'native', 'inprocess', 'sessions'] + (['reader'] if args.reader else [])
    if args.previous_v2:
        modes = ['v1','previous-v2','sessions']
    if args.compare_batch:
        modes.append('prior-batch')
    if args.compare_decisions:
        modes.append('prior-decisions')
    if args.compare_lifecycle:
        modes.append('prior-lifecycle')
    if args.compare_journal:
        modes.extend(['prior-journal', 'per-call-journal'])
    if args.compare_macd:
        modes.append('prior-macd')
    times = {mode: [] for mode in modes}
    peaks = {mode: [] for mode in modes}
    reference = None
    expected_decisions = None
    for index in range(args.rounds + 1):
        rotation = max(0, index - 1) % len(modes)
        for mode in modes[rotation:] + modes[:rotation]:
            # Each worker gets an independent, pristine database including the same saved plan.
            for suffix in ('-wal', '-shm'):
                Path(str(database) + suffix).unlink(missing_ok=True)
            shutil.copyfile(directory / 'snapshot.db', database)
            source = args.v1.resolve() if mode == 'v1' else ROOT
            if mode == 'previous-v2':
                source = args.previous_v2.resolve()
            run = json.loads(invoke('sessions' if mode == 'previous-v2' else mode, source, verify=index == 0))
            # Python value equality conflates integers, floats, booleans and signed zero.
            # Compare their canonical JSON outside the measured job interval.
            result_bytes = json.dumps(run['results'], sort_keys=True, allow_nan=False).encode()
            if reference is None:
                reference = result_bytes
                expected_decisions = run['decisions']
                if expected_decisions[0] != args.symbols * 20:
                    raise RuntimeError('missing scan decisions')
            if index == 0 and run['decisions'] != expected_decisions:
                raise RuntimeError(f'{mode} decision window differs from V1')
            if reference != result_bytes:
                raise RuntimeError(f'{mode} job results differ from V1')
            if index:
                times[mode].append(round(run['seconds'] * 1000, 2))
                peaks[mode].append(run['python_peak_mib'])
    digest = hashlib.sha256(reference).hexdigest()
    print(json.dumps(dict(symbols=args.symbols, bars_per_symbol=args.bars, period=args.period, matched=run['hits'],
                          results_sha256=digest, decision_count=expected_decisions[0],
                          decisions_sha256=expected_decisions[1], elapsed_ms=times, python_peak_mib=peaks,
                          median_ms={k: statistics.median(v) for k, v in times.items()}), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1', type=Path, help='clean checkout of the original V1 source')
    parser.add_argument('--previous-v2', type=Path, help='compare an older V2 checkout with V1 and current V2; an extension in that checkout takes precedence over the installed one')
    parser.add_argument('--reader', type=Path, help='also measure the Rust HTTP cache')
    parser.add_argument('--period', choices=('1d','120m','240m'), default='1d')
    parser.add_argument('--rounds', type=int, default=4)
    parser.add_argument('--symbols', type=int, default=128)
    parser.add_argument('--bars', type=int, default=512)
    parser.add_argument('--compare-batch', action='store_true', help='also time the preceding scan work planner and result assembly')
    parser.add_argument('--compare-decisions', action='store_true', help='also time Python decision assembly on the same Rust scan backend')
    parser.add_argument('--compare-lifecycle', action='store_true', help='also time Python checkpoints and control polling on the same Rust journal')
    parser.add_argument('--compare-journal', action='store_true', help='also time the preceding Python scan journal')
    parser.add_argument('--compare-macd', action='store_true', help='also time the preceding production MACD implementation')
    parser.add_argument('--worker', choices=('seed', 'v1', 'python', 'native', 'inprocess', 'sessions', 'prior-batch', 'prior-macd', 'prior-journal', 'per-call-journal', 'prior-lifecycle', 'prior-decisions', 'reader'), help=argparse.SUPPRESS)
    parser.add_argument('--directory', type=Path, help=argparse.SUPPRESS)
    parser.add_argument('--verify', action='store_true', help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.worker == 'seed':
        seed(args.directory, args.symbols, args.bars, args.period)
    elif args.worker:
        print(json.dumps(run_job(args.directory, args.worker, args.reader, args.verify)))
    elif args.v1 and args.rounds > 0 and args.bars >= 70 and args.symbols > 0:
        if args.reader:
            args.reader = args.reader.resolve(strict=True)
        with tempfile.TemporaryDirectory(prefix='scan-jobs-') as tmp:
            compare(args, Path(tmp))
    else:
        parser.error('specify --v1, positive rounds/symbols and at least 70 bars')
