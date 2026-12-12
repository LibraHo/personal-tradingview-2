"""Closing defense prices for the rules selectable in TradingPlanEditor."""
import sys

from nasmarket_scan_native import plan_defense, plan_six_boundary

from .indicators import calculate
from .sixpulse import DEFAULTS


def six_boundary(bars, condition):
    return plan_six_boundary(bars, condition, DEFAULTS, sys.version_info >= (3, 12))


def defense_value(plan, bars):
    return plan_defense(plan, bars, calculate, six_boundary)
