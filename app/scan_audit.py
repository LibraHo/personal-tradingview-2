"""Immutable scope and effective condition snapshots for scan history."""
import hashlib
import json
import time
from nasmarket_scan_native import (scan_execution_plan, scan_scope_snapshot, scan_scope_summary as scope_summary,
                                   scan_job_summary as job_summary)
from .advanced_indicators import DEFAULTS as ADVANCED_DEFAULTS
from .tdx_indicators import SPEC as TDX_SPEC


DEFAULT_PARAMS = {
    **{name: {'period': period} for name, period in
       [('SMA', 20), ('EMA', 20), ('RSI', 14), ('VOLUME', 20), ('DMI', 14), ('ATR', 14)]},
    'MACD': {'fast': 12, 'slow': 26, 'signal': 9},
    'BOLL': {'period': 20, 'stddev': 2},
    **ADVANCED_DEFAULTS,
}
FORMULA_REVISION = hashlib.sha256(json.dumps(TDX_SPEC, sort_keys=True).encode()).hexdigest()


def execution_plan(plan):
    return scan_execution_plan(plan, DEFAULT_PARAMS, TDX_SPEC['indicators'], FORMULA_REVISION)


def scope_snapshot(scope, workspace, frozen_monitor=None):
    return scan_scope_snapshot(scope, workspace, frozen_monitor, time.time)
