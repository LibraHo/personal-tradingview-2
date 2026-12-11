import importlib.util
import itertools
import unittest

from app.scan_engine import aligned_index, temporal_check


@unittest.skipUnless(importlib.util.find_spec('nasmarket_scan_native'), 'optional native wheel')
class NativeRuleTimelineTests(unittest.TestCase):
    def test_history_evidence_and_unknown_streak_origins(self):
        from nasmarket_scan_native import RuleTimeline
        for states in itertools.product((None, False, True), repeat=4):
            for mode in ('current', 'streak', 'all', 'any', 'count'):
                for maximum in (None, 2):
                    rule = dict(temporal=mode, window=3, min_count=1, max_count=maximum)
                    timeline = RuleTimeline([], [], [], states, mode, 1, 3, 1, maximum)
                    for index in range(len(states)):
                        self.assertEqual(timeline.check(index, False, 0, False),
                                         (index-1, *temporal_check(states, index-1, rule)))

    def test_cross_period_decisions_match_v1_with_shifted_bar_labels(self):
        from nasmarket_scan_native import RuleTimeline
        ends = [15, 25, 45, 50]
        starts = [5, 15, 35, 40]
        for confirmed in itertools.product((False, True), repeat=len(ends)):
            rows = [dict(confirmed=value) for value in confirmed]
            states = [True, False, True, None]
            timeline = RuleTimeline(ends, starts, confirmed, states, 'current', 2, 1, 1, None)
            for cutoff in [0, 5, 14.99, 15, 25, 35, 40, 45, 50, 55]:
                for preview in (True, False):
                    index = aligned_index(0, rows, ends, starts, cutoff, preview, True)-2
                    self.assertEqual(timeline.check(0, True, cutoff, preview),
                                     (index, *temporal_check(states, index, {})))
