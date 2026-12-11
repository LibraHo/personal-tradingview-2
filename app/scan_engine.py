"""Read-only scanner uses the same indicator calculations as the chart."""
import os
import sys
import time

from nasmarket_scan_native import (
    RuleTimeline as _native_timeline, ScanRules as _native_scan_rules,
    compare_series as _compare_numeric_series, scan_compare_exact, scan_compare_point,
    scan_evaluate, scan_graph_history, scan_operand, scan_operand_history,
    scan_rule_history, scan_validate_plan,
)
from .indicators import calculate, check_inputs
from .sixpulse import DEFAULTS as SIX_DEFAULTS
from .stock_watch_signals import STRUCTURE_LINES, structure_lines, DIVERGENCE_LINES, divergence_lines
from .tdx_indicators import SPEC as TDX_SPEC

_native_compare = _compare_numeric_series if os.getenv('NAS_MARKET_RUST_COMPARE') == '1' else None

PERIODS = {'1m','5m','15m','30m','60m','120m','240m','1d','1w','1mo'}
LINES = {'PRICE':['close','open','high','low','volume'], 'NUMBER':[],
 'SMA':['main'],'EMA':['main'],'SIXPULSE':['REDS','GREENS','MACD','KDJ','RSI','LWR','BBI','MTM'],
 'MFI':['main'], 'KC':['upper','mid','lower'], 'TRIX':['main','signal'], 'PPO':['main','signal','hist'], 'AROON':['up','down'], 'AO':['hist'],
 'KDJ':['k','d','j'], 'MACD':['macd','signal','hist', *STRUCTURE_LINES, *DIVERGENCE_LINES],'RSI':['main'],'BOLL':['upper','mid','lower'],
 'VOLUME':['volume','average'],'DMI':['plus_di','minus_di','adx'],'ATR':['main'], 'VORTEX':['VI+','VI-']}
OPS = {'gt','gte','lt','lte','eq','cross_above','cross_below','reach','fall','enter_eq','rise_eq','fall_eq'}
LINES.update({name: [key for key, value in item['outputs'].items() if value is not None]
              for name, item in TDX_SPEC['indicators'].items()})


def validate_plan(p):
    return scan_validate_plan(p, PERIODS, OPS, LINES, TDX_SPEC['indicators'])


class HistoryShortage(ValueError):
    def __init__(self, period, needed, available):
        self.period, self.needed, self.available = period, needed, available
        super().__init__(f'{period} 指标历史不足：至少需要 {needed} 根，当前可用 {available} 根')


def graph_history():
    return scan_graph_history(TDX_SPEC['nodes'])


GRAPH_HISTORY = graph_history()
DEFAULT_PERIODS = {'SMA':20,'EMA':20,'RSI':14,'BOLL':20,'VOLUME':20,'DMI':14,'ATR':14}


def operand_history(o):
    return scan_operand_history(o, sys.modules[__name__])


def rule_history(rule):
    return scan_rule_history(rule, sys.modules[__name__])


def series(bars, o):
    return scan_operand(bars, o, sys.modules[__name__])


def compare(a, b, op, j):
    return scan_compare_point(a, b, op, j)


def compare_series(left, right, op):
    if _native_compare is not None:
        states = _native_compare(left, right, op)
        if states is not None:
            return states
    return scan_compare_exact(left, right, op)


def evaluate(data, plan, period, history_limit=None, *, strict=False, since=None):
    """Evaluate each decision using only candles available at that instant."""
    return scan_evaluate(sys.modules[__name__], data, plan, period, history_limit, bool(strict), since)
