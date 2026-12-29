import tempfile
import unittest
from contextlib import nullcontext
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from app.chan_archive import older
from fastapi import HTTPException


class ChanArchiveTest(unittest.TestCase):
    def test_reopen_and_rebuild(self):
        with tempfile.TemporaryDirectory() as root:
            rows = [dict(time=t, session='regular', open=11, high=12, low=9, close=10, volume=3)
                    for t in range(1, 9)]
            market = SimpleNamespace(DB=str(Path(root) / 'market.sqlite3'),
                validate=lambda *args: args, chart_prices=lambda *_: nullcontext(),
                scope_for=lambda *_: 'opend/qfq/rev', _read_cached_bars=lambda *args, **kw: rows)
            chart = SimpleNamespace(symbol='SH.601211', period='30m', mode='regular',
                                    six=False, chan_policy='balanced', adjustment=None)
            with patch('app.structure.report_anchors', return_value=[]), patch(
                    'app.structure.structure_evidence', side_effect=lambda *a, **kw: {
                        'tail': [[8,11]], 'segments': [{'confirmed': None}, {'confirmed': 6}],
                        'analysis': {'previews':[{}]}, 'strokes': [[2,11]]}) as calculate:
                first = older(market, chart, 8)
                self.assertEqual(calculate.call_args.args[0][-1][0], 7)
                self.assertEqual(first['structure']['segments'], [{'confirmed':6}])
                self.assertEqual(first['structure']['tail'], [])
                self.assertEqual(older(market, chart, 8), first)
                self.assertEqual(calculate.call_count, 1)
                rows[3]['high'] += 1
                older(market, chart, 8)
                chart.six = True
                older(market, chart, 8)
                self.assertEqual(calculate.call_count, 3)
                with self.assertRaises(HTTPException):
                    older(market, chart, 9)
