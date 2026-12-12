import importlib.util
import json
import os
import random
import unittest
from pathlib import Path
from unittest.mock import patch

from app import analysis_drawings, chart_patterns
from test_chart_patterns import sample
from nasmarket_scan_native import chart_patterns_exact


def shapes():
    paths = (
        [(0, 110), (4, 98), (9, 108), (14, 98.3), (18, 104), (21, 108), (26, 98.2), (32, 112)],
        [(0, 105), (4, 99), (8, 106), (13, 101), (18, 108), (23, 103), (27, 110)],
        [(0, 90), (7, 110), (10, 105), (13, 109), (16, 104), (19, 108), (22, 103), (25, 111)],
    )
    for path in paths:
        for mirror in (False, True):
            rows = sample(path, mirror)
            for convert in (float, int):
                converted = [[r[0], *map(convert, r[1:])] for r in rows]
                for count in range(1, len(rows)+1):
                    yield converted[:count]
    for seed in range(120):
        rng = random.Random(seed)
        path = [(0, 100)]
        for _ in range(15):
            at, value = path[-1]
            path.append((at+rng.randint(3, 8), value+rng.randint(-12, 12)))
        yield sample(path)


class NativePatternTests(unittest.TestCase):
    def test_shapes_and_drawing_ids(self):
        reference = chart_patterns_exact
        if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
            spec = importlib.util.spec_from_file_location('price_pattern_reference', Path(root)/'app/chart_patterns.py')
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            reference = module.chart_patterns
        labels = set()
        for bars in shapes():
            turns = analysis_drawings.pivots(bars)
            if chart_patterns._native_patterns:
                self.assertIsNotNone(chart_patterns._native_patterns(bars, turns))
            actual = chart_patterns.chart_patterns(bars, turns)
            expected = reference(bars, turns)
            self.assertEqual(json.dumps(actual), json.dumps(expected))
            self.assertEqual(json.dumps(chart_patterns_exact(bars, turns)), json.dumps(expected))
            drawings = analysis_drawings.pattern_proposals(bars)
            with patch.object(analysis_drawings, 'chart_patterns', reference):
                self.assertEqual(json.dumps(drawings), json.dumps(analysis_drawings.pattern_proposals(bars)))
            labels.update(s['label'] for s in actual)
        self.assertEqual(labels, {'W 底', 'M 顶', '多重底', '多重顶', '下降压力趋势线', '上升支撑趋势线', '上升旗形', '下降旗形'})

    def test_unbounded_integer_and_unsorted_turn_compatibility(self):
        bars = [[i, 10**50, 10**50+10, 10**50, 10**50+3, 0] for i in range(24)]
        for rows, turns in [(bars, [(4, 3), (10, 3)]), (sample([(0,100),(23,101)]), [(12, 2), (8, 3)])]:
            if chart_patterns._native_patterns:
                self.assertIsNone(chart_patterns._native_patterns(rows, turns))
            self.assertEqual(chart_patterns.chart_patterns(rows, turns), [])

        # A double bottom survives even though all prices round to the same float.
        base = 10**50
        rows = sample([(0,110),(4,98),(9,108),(14,98),(18,104)])
        rows = [[r[0], *(base + round(x*100) for x in r[1:5]), 100] for r in rows]
        shape, = chart_patterns.chart_patterns(rows, [(4, 3), (9, 2), (14, 3)])
        self.assertEqual(shape['label'], 'W 底')
        self.assertEqual(shape['paths'][-1], ((4, base+10835), (18, base+10835)))
