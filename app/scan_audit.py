"""Immutable scope and effective condition snapshots for scan history."""
import hashlib
import json
import time
from nasmarket_scan_native import (scan_execution_plan, scan_scope_snapshot, scan_scope_summary as scope_summary,
                                   scan_job_summary as job_summary)
from .scan_engine import DEFAULT_PARAMS
from .tdx_indicators import SPEC as TDX_SPEC


FORMULA_REVISION = hashlib.sha256(json.dumps(TDX_SPEC, sort_keys=True).encode()).hexdigest()


def execution_plan(plan):
    return scan_execution_plan(plan, DEFAULT_PARAMS, TDX_SPEC['indicators'], FORMULA_REVISION)


def scope_snapshot(scope, workspace, frozen_monitor=None):
    return scan_scope_snapshot(scope, workspace, frozen_monitor, time.time)
