from __future__ import annotations
from .indicator_math import smooth, native_macd, native_rsi, native_directional
import json
import os
import sys
from nasmarket_scan_native import indicator_inputs, indicator_sma, indicator_ema, indicator_calculate
from pathlib import Path
from .market_data import ADJUSTMENTS
from .extra_indicators import calculate_extra
from .advanced_indicators import calculate_advanced
from .tdx_indicators import calculate_tdx


INPUTS = json.loads(Path(__file__).with_name('indicator_inputs.json').read_text(encoding='utf8'))
FIELD_NAMES = {'volume': '成交量（股）', 'turnover': '成交额', 'chip_winner_95': '逐根历史 WINNER(0.95×收盘价)', 'chip_cost_85': '逐根历史 COST(85)'}

_native_bbi = _native_vwap = _native_sma = _native_bollinger = None
if (os.getenv('NAS_MARKET_RUST_SMA', '1') == '1'
        and sys.implementation.name == 'cpython'
        and sys.version_info[:2] in ((3, 11), (3, 12))):
    try:
        from nasmarket_scan_native import bbi as _native_bbi, vwap as _native_vwap
        from nasmarket_scan_native import sma as _native_sma, bollinger as _native_bollinger
    except ImportError:
        pass


def check_inputs(bars, name, fields=None):
    return indicator_inputs(INPUTS.get(name, {}), bars, name, fields, FIELD_NAMES, ADJUSTMENTS)


def sma(values, n):
    return indicator_sma(values, n, _native_sma, sys.version_info[:2] == (3, 12))


def ema(values, n):
    return indicator_ema(values, n, smooth)


def calculate(bars, name, params=None, reset='session'):
    return indicator_calculate(sys.modules[__name__], bars, name, params, reset, sys.version_info[:2] == (3, 12))
