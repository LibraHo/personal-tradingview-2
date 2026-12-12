"""Protect the shared gateway's history quota during a side-by-side trial."""
import time

from .opend_market import OpenDMarket
from .market_data import QuotePermissionError


class TrialQuotes(OpenDMarket):
    def __init__(self, *args):
        super().__init__(*args)
        self._checked = None
        self._covered = set()
        self._new = set()
        self._remaining = 0

    def _reserve(self, code):
        # Hourly subscriptions may already hold the provider's reentrant lock.
        with self.lock:
            now = time.monotonic()
            if self._checked is None or now - self._checked >= 600:
                self._checked = now
                self._covered.clear()
                self._remaining = 0
                ctx = self.ensure()
                self.rate_limit()
                status, data = ctx.get_history_kl_quota(get_detail=True)
                if status == 0:
                    _, remaining, details = data
                    self._covered.update(item['code'] for item in details)
                    self._remaining = max(0, int(remaining) - 50)
            if code in self._covered or code in self._new:
                return
            if len(self._new) >= 8 or self._remaining <= 0:
                raise QuotePermissionError('并行验收限制新增历史额度，请使用已缓存或已占用额度的标的')
            self._new.add(code)
            self._remaining -= 1

    def fetch_bars(self, key, days, end_date, adjustment):
        self._reserve(key[0])
        return super().fetch_bars(key, days, end_date, adjustment)
