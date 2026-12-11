"""Bounded declarative conditions; strategy code never receives broker access."""
from nasmarket_scan_native import strategy_evaluate as evaluate, validate_strategy

from .indicators import calculate, check_inputs
from .python_indicator_worker import validate_code, validate_inputs

PERIOD_SECONDS={'1m':60,'5m':300,'15m':900,'30m':1800,'60m':3600}
BUILTINS={'EMA','SMA','VWAP','BBI','MACD','RSI','BOLL','ATR','DMI','VOLUME'}
OPS={'cross_above','cross_below','gt','gte','lt','lte','eq'}
