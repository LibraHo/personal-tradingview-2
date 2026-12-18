import tempfile
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

try:
    from app.opend_connection import QuoteBudgetFull, _reserve_quote
except ModuleNotFoundError as exc:
    if exc.name != 'nasmarket_scan_native':
        raise
    _reserve_quote = None


@unittest.skipUnless(_reserve_quote, 'requires native OpenD transport')
class QuoteBudgetTest(unittest.TestCase):
    def test_parallel_snapshot_and_independent_option_window(self):
        with tempfile.TemporaryDirectory() as folder:
            db = Path(folder) / 'quota.sqlite3'

            def request(proto):
                try:
                    _reserve_quote(proto, db)
                    return True
                except QuoteBudgetFull:
                    return False

            with patch('app.opend_connection.time.monotonic', return_value=100):
                with ThreadPoolExecutor(max_workers=4) as pool:
                    self.assertEqual(sum(pool.map(request, [3203] * 65)), 54)
                self.assertEqual(sum(request(3209) for _ in range(12)), 9)
                self.assertTrue(request(1004))
            with patch('app.opend_connection.time.monotonic', return_value=132):
                self.assertTrue(request(3203))
