import math
import unittest

from app.indicators import calculate
from app.scan_engine import series, validate_plan


def bars(closes):
    return [dict(time=i, open=c, high=c+1, low=c-1, close=c, volume=None) for i, c in enumerate(closes)]


class VortexTests(unittest.TestCase):
    def test_gap_absolute_distances_and_rolling_ratio(self):
        rows = [dict(high=h, low=l, close=c, volume=None) for h, l, c in
                [(12, 10, 11), (13, 11.5, 12.5), (10, 8, 9), (9, 7, 8)]]
        result = calculate(rows, 'VORTEX', {'period': 2})
        self.assertEqual(list(result), ['VI+', 'VI-'])
        for key, expected in [('VI+', [None, None, 4.5/6.5, 2.5/6.5]),
                              ('VI-', [None, None, 5.5/6.5, 8/6.5])]:
            self.assertEqual(result[key][:2], expected[:2])
            for actual, value in zip(result[key][2:], expected[2:]):
                self.assertAlmostEqual(actual, value)
        one = calculate(rows, 'VORTEX', {'period': 1})
        self.assertEqual(one['VI+'][:2], [None, 1.5])
        self.assertEqual(one['VI-'][:2], [None, 0.25])

    def test_default_requires_fourteen_movements(self):
        rows = bars(list(range(20)))
        result = calculate(rows, 'VORTEX')
        self.assertEqual(result['VI+'][:14], [None]*14)
        self.assertEqual(result['VI+'][14:], [1.5]*6)
        self.assertEqual(result['VI-'][14:], [0.5]*6)

    def test_zero_range_empty_and_short_history(self):
        self.assertEqual(calculate([], 'VORTEX'), {'VI+': [], 'VI-': []})
        flat = [dict(high=10, low=10, close=10, volume=None)]*20
        for rows in (flat, bars([10]), bars([10, 11, 12])):
            result = calculate(rows, 'VORTEX')
            self.assertTrue(all(x is None for values in result.values() for x in values))
        resumed = flat+bars([11, 12, 13])
        result = calculate(resumed, 'VORTEX', {'period': 2})
        self.assertTrue(all(x is None or math.isfinite(x) for values in result.values() for x in values))
        self.assertIsNotNone(result['VI+'][-1])

    def test_parameters_and_no_lookahead(self):
        rows = bars([10+i*.2+math.sin(i) for i in range(80)])
        for invalid in (0, -1, 1.5, 2001, True, '14', None, math.inf, math.nan):
            with self.subTest(period=invalid), self.assertRaises(ValueError):
                calculate(rows, 'VORTEX', {'period': invalid})
        full = calculate(rows, 'VORTEX')
        self.assertEqual(calculate(rows[:60], 'VORTEX'), {k: v[:60] for k, v in full.items()})
        corrected = rows[:-1]+[dict(rows[-1], high=rows[-1]['high']+5)]
        after = calculate(corrected, 'VORTEX')
        self.assertEqual({k: v[:-1] for k, v in full.items()}, {k: v[:-1] for k, v in after.items()})
        self.assertNotEqual(full['VI+'][-1], after['VI+'][-1])

    def test_scanner_accepts_both_lines_and_preserves_warmup(self):
        left = {'name': 'VORTEX', 'line': 'VI+', 'params': {'period': 2}}
        right = dict(left, line='VI-')
        validate_plan({'periods': ['1d'], 'rules': [{'left': left, 'right': right, 'op': 'cross_above'}]})
        rows = bars([5, 4, 3, 8])
        a, b = series(rows, left), series(rows, right)
        self.assertEqual(a[:2], [None, None])
        self.assertLess(a[2], b[2])
        self.assertGreater(a[3], b[3])


if __name__ == '__main__':
    unittest.main()
