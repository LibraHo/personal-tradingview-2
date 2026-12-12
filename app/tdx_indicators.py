"""TongdaXin formula catalog shared by the Rust scanner and browser."""
import json
from pathlib import Path
import sys

from nasmarket_scan_native import TdxGraph, evaluate_graph

SPEC = json.loads(Path(__file__).with_name('tdx_formulas.json').read_text(encoding='utf-8'))
NAMES = set(SPEC['indicators'])
_PROGRAMS = {name: i for i, name in enumerate(SPEC['indicators'])}
_graph = TdxGraph(json.dumps([SPEC['nodes'], [list(p['outputs'].values()) for p in SPEC['indicators'].values()]]).encode())


def calculate_tdx(bars, name, params=None):
    return _graph.indicator(bars, name, SPEC, _PROGRAMS, sys.version_info >= (3, 12))
