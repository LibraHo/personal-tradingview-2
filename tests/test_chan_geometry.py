"""Offline V2 drawing regression. Synthetic OHLCV only, no brokerage or saved charts."""
import json
import unittest

import nasmarket_scan_native as native
from replay_chan import window, check_geometry


class ChanGeometry(unittest.TestCase):
    def test_disconnected_qqq_like_suffix(self):
        rows = [[1700000000+i*1800, v, v+1, v-1, v, 1000]
                for i in range(160) for v in [100 + abs(i%16-8)]]
        anchors = [(8,3),(16,2),(24,3),(32,2),(40,3),(48,2),(56,3),(64,2),(72,3)]
        result = json.loads(native.chan_report(rows, anchors, '30m', True, False, len(anchors)))
        check_geometry(rows, anchors, result)
        self.assertEqual(result['tail_bars'], 87)
        self.assertGreater(len(result['tail']), 5)
        self.assertEqual(len(result['strokes']), len(anchors))
        self.assertTrue(all(p['index'] < len(anchors) for p in result['candidates']))

    def test_early_extreme_survives_every_prefix(self):
        # An early wide swing followed by a long narrow platform reproduces
        # the six-stroke clipping bug. Mirror it to cover both price directions.
        for period, sign, seconds in [('5m', -1, 300), ('30m', 1, 1800), ('1d', 1, 86400)]:
            rows = []
            for i in range(159):
                v = 100 + sign * (abs(i % 12 - 6) + (7 if i == 24 else 0))
                rows.append([1700000000 + i*seconds, v, v+1, v-1, v, 1000+i])
            long_zone = False
            for end in range(20, len(rows)+1):
                with self.subTest(period=period, end=end):
                    sample, chain, count = window(rows[:end])
                    report = json.loads(native.chan_report(sample, chain, period, False, False, count))
                    check_geometry(sample, chain, report)
                    for z in report['platforms']:
                        if z['end'] - z['start'] > 6:
                            long_zone = True
                            self.assertEqual(z['range_high'] if sign > 0 else z['range_low'], 100 + 14*sign)
            self.assertTrue(long_zone, 'fixture did not exercise the former six-stroke cutoff')
