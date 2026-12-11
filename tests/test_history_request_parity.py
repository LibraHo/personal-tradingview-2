"""Exercise the public chart history request and refresh decisions against frozen V1 without an OpenD socket."""

import asyncio
from contextlib import ExitStack
from datetime import datetime
import importlib
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from app import main
from test_order_preview_parity import legacy


def old_market():
    return importlib.import_module(legacy().__package__ + ".main")


class HistoryRequestParity(unittest.IsolatedAsyncioTestCase):
    def test_days_and_refresh_calendar(self):
        old = old_market()
        instant = 1773059400

        class Clock(datetime):
            @classmethod
            def now(cls, zone=None):
                return cls.fromtimestamp(instant, zone)

        def replay(m):
            results = []
            with patch.object(m, "datetime", Clock):
                for symbol in ("SH.600000", "SZ.000001", "US.AAPL", "us.aapl"):
                    for period in (
                        "1m",
                        "5m",
                        "15m",
                        "30m",
                        "60m",
                        "120m",
                        "240m",
                        "1d",
                        "1w",
                        "1mo",
                        "other",
                    ):
                        results.append(
                            (
                                m.default_history_days(period, symbol),
                                m.retention_days(period, symbol),
                            )
                        )
                    for known in (0, 5, 30):
                        for latest in (
                            None,
                            instant - 35 * 86400,
                            instant - 23 * 3600,
                            instant + 25 * 3600,
                        ):
                            results.append(
                                m.refresh_span(
                                    (symbol, "5m", "regular"),
                                    15,
                                    known,
                                    latest,
                                    instant - 4 * 86400,
                                )
                            )
            return results

        self.assertEqual(replay(old), replay(main))

    async def test_previews_forced_refreshes_and_store_failures(self):
        old = old_market()

        async def replay(m, prefer, force, known, rows, receipt, source, stamp):
            calls = []
            key = ("US.TEST", "5m", "all")
            scoped = ("fixture", *key)
            now = 1000.0
            last = {} if stamp is None else {scoped: stamp}
            failures = {("old",): (980.0, "timeout", "old")}
            if receipt is not None:
                failures[scoped] = (receipt, "previous", "saved error")

            def history(*args):
                calls.append(("fetch", args))
                if source == "offline":
                    raise RuntimeError("offline")
                if source == "denied":
                    raise m.QuotePermissionError("restricted")

            def save(*args):
                calls.append(("save", args))
                if source == "database":
                    raise RuntimeError("disk unavailable")

            def read(*args):
                calls.append(("read", args))
                return [{"close": 12}] if rows else []

            def sync(*args):
                calls.append(("sync", args))
                return known, 4950.0, None

            with ExitStack() as ctx:
                for attr, value in {
                    "time": SimpleNamespace(monotonic=lambda: now, time=lambda: 5000.0),
                    "cache_key": lambda k: scoped,
                    "fetch_locks": {},
                    "last_fetch": last,
                    "history_failures": failures,
                    "REFRESH": 120,
                    "sync_state": sync,
                    "save_sync_state": save,
                    "read_bars": read,
                    "market_data": SimpleNamespace(
                        history=history,
                        for_market=lambda *a: SimpleNamespace(
                            provider=SimpleNamespace(source_id="synthetic")
                        ),
                    ),
                    "refresh_span": lambda *args: 8,
                    "refresh_history": m.refresh_history.__wrapped__,
                }.items():
                    ctx.enter_context(patch.object(m, attr, value))
                try:
                    value = await m.bars.__wrapped__(
                        *key, days=14, limit=10**80, refresh=force, prefer_cache=prefer
                    )
                except Exception as exc:
                    value = (
                        type(exc).__name__,
                        getattr(exc, "status_code", None),
                        getattr(exc, "detail", str(exc)),
                    )
            return value, calls, last, failures

        for stamp, known, receipt, source in [
            (None, 0, None, "ok"),
            (None, 30, None, "ok"),
            (900.0, 30, None, "ok"),
            (879.0, 30, None, "denied"),
            (880.0, 30, None, "offline"),
            (1000.0, 30, None, "ok"),
            (None, 0, 985.0, "offline"),
            (None, 0, 985.1, "offline"),
            (None, 0, 1000.0, "ok"),
            (None, 0, None, "database"),
        ]:
            for prefer in (False, True):
                for rows in (False, True):
                    for force in (False, True):
                        args = (prefer, force, known, rows, receipt, source, stamp)
                        with self.subTest(args=args):
                            self.assertEqual(
                                await replay(old, *args), await replay(main, *args)
                            )

    async def test_validation_and_cancellation_do_not_fetch_or_record(self):
        for m in (old_market(), main):
            with self.assertRaises(m.HTTPException) as caught:
                await m.bars.__wrapped__("INVALID", "5m", "all")
            self.assertEqual(caught.exception.status_code, 400)
            entered = asyncio.Event()

            async def awaiting(*args):
                entered.set()
                await asyncio.Future()

            fetch = Mock()
            with (
                patch.object(m, "fetch_locks", {}),
                patch.object(
                    m, "asyncio", SimpleNamespace(Lock=asyncio.Lock, to_thread=awaiting)
                ),
                patch.object(m, "save_sync_state", fetch),
                patch.object(m, "history_failures", {}),
            ):
                task = asyncio.create_task(
                    m.refresh_history.__wrapped__(("US.TEST", "5m", "all"), 14)
                )
                await entered.wait()
                task.cancel()
                with self.assertRaises(asyncio.CancelledError):
                    await task
                self.assertFalse(m.fetch_locks[("US.TEST", "5m", "all")].locked())
                self.assertFalse(m.history_failures)
                fetch.assert_not_called()
