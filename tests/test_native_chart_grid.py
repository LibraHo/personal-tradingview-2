import importlib.util
import itertools
import os
from pathlib import Path
from collections import UserDict
import unittest
from datetime import date, timedelta

from app import chart_projection


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeChartGridTests(unittest.TestCase):
    def setUp(self):
        root=os.getenv('NAS_MARKET_V1_REFERENCE') or os.getenv('NAS_MARKET_V1_TRADE_REFERENCE')
        if not root:self.skipTest('requires frozen V1 chart projection')
        spec=importlib.util.spec_from_file_location('_v1_grid',Path(root)/'app/chart_projection.py')
        self.old=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.old)

    def test_calendar_projection_matches_the_chart_reference(self):
        for anchor in (date(2025, 3, 5), date(2026, 10, 30), date(2026, 12, 30)):
            days = {str(anchor + timedelta(days=i)): ('WHOLE', 'MORNING', 'AFTERNOON', 'CLOSED')[i % 4]
                    for i in reversed(range(-2, 36))}
            for market, period, mode, label in itertools.product(
                ('US', 'CN'), ('1m', '60m', '120m', '240m', '1d', '1w', '1mo'),
                ('all', 'extended', 'regular'), ('start', 'end', 'date'),
            ):
                with self.subTest(anchor=anchor, market=market, period=period, mode=mode, label=label):
                    args=(days, market, period, mode, label, anchor)
                    self.assertEqual(chart_projection.chart_grid(*args),self.old.chart_grid(*args))

    def test_legacy_calendar_dates_and_custom_periods(self):
        def observe(fn,*args):
            try:return fn(*args)
            except Exception as exc:return type(exc).__name__,str(exc)
        anchor=date(2025,3,4)
        calendars=[UserDict({'20250304':'WHOLE','2025-W10-4':'MORNING'}),
                   {'2025-03-05':'AFTERNOON','mistyped':'CLOSED'},
                   {'2025-03-05':'CLOSED'}, {'1880-01-02':'WHOLE'},
                   {'2025-03-05':['WHOLE']}, {'20250306':'WHOLE','2025-03-07':'MORNING'}]
        for days,market,period in itertools.product(calendars,('US','CN','another'),('90m','1w','1mo','0m','-5m','badm','1d')):
            for label in ('start','end'):
                args=(days,market,period,'all',label,anchor)
                self.assertEqual(observe(chart_projection.chart_grid,*args),observe(self.old.chart_grid,*args))
