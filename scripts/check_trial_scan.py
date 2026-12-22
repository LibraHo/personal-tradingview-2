"""Replay anonymous samples from an immutable market snapshot in an offline container.

Run with --network none and mount a completed SQLite backup read-only at
/snapshot/market.sqlite3. Only OHLCV bars are read. No production jobs, profiles,
contacts or settings enter the temporary scanner database.
"""
import asyncio
from contextlib import closing, contextmanager
from datetime import datetime
import json
import math
import os
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch
from zoneinfo import ZoneInfo


def sample(source, market, base, higher):
    """Build closed, contiguous higher bars from the same end-labelled series."""
    from app.scan_calendar import annotate

    zone = ZoneInfo("America/New_York" if market == "US" else "Asia/Shanghai")
    prefix = "US.%" if market == "US" else "SH.%"
    period = f"{base}m"
    candidates = source.execute(
        "SELECT scope,symbol FROM bars WHERE period=? AND mode='regular' "
        "AND scope LIKE 'opend/qfq/%' AND symbol LIKE ? "
        "GROUP BY scope,symbol HAVING count(*)>=32 ORDER BY count(*) DESC LIMIT 20",
        (period, prefix),
    )
    for scope, symbol in candidates:
        rows = source.execute(
            "SELECT time,open,high,low,close,volume FROM bars WHERE scope=? AND symbol=? "
            "AND period=? AND mode='regular' ORDER BY time DESC LIMIT 800",
            (scope, symbol, period),
        ).fetchall()[::-1]
        buckets = {}
        observed_days = {}
        for row in rows:
            if any(v is None or not math.isfinite(v) for v in row) or row["close"] <= 0:
                continue
            dt = datetime.fromtimestamp(row["time"], zone)
            minute = dt.hour * 60 + dt.minute
            if not (570 < minute <= (960 if market == "US" else 690)
                    or market == "CN" and 780 < minute <= 900):
                continue
            observed_days[dt.date().isoformat()] = "WHOLE"
            block = (row["time"] - 1) // (higher * 60)
            buckets.setdefault(block, []).append(dict(row, bar_label="end"))
        low, high = [], []
        for block, group in buckets.items():
            expected = range(block * higher * 60 + base * 60, (block + 1) * higher * 60 + 1, base * 60)
            if [bar["time"] for bar in group] != list(expected):
                continue
            low.extend(group)
            high.append(dict(time=group[-1]["time"], open=group[0]["open"],
                             high=max(b["high"] for b in group), low=min(b["low"] for b in group),
                             close=group[-1]["close"], volume=sum(b["volume"] for b in group),
                             bar_label="end"))
        if len(high) >= 5:
            # Anonymize the symbol before the scanner writes its first record.
            code = "US.TEST" if market == "US" else "SH.600000"
            periods = {period: low, f"{higher}m": high}
            data = {p: annotate(bars, code, p, observed_days, low[-1]["time"] + 1)
                    for p, bars in periods.items()}
            return code, data
    raise RuntimeError("no contiguous regular-session sample")


async def replay(path, market, code, data):
    from app.notifications import Notifications
    from app.scan_engine import evaluate
    from app.scan_service import ScanService, TERMINAL_STATUSES

    @contextmanager
    def db():
        with closing(sqlite3.connect(path)) as connection:
            connection.row_factory = sqlite3.Row
            with connection:
                yield connection

    host = SimpleNamespace(connect_db=db)
    service = ScanService(host, None, database_path=lambda: path)
    service.init()
    with db() as conn:
        conn.executescript("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT);"
                           "CREATE TABLE symbol_names(symbol TEXT,name TEXT);")

    async def resolve(scope, **options):
        return [{"symbol": code, "name": "offline", "groups": []}]

    async def load(symbol, period, **options):
        assert symbol == code
        return data[period]

    service.resolve, service.load = resolve, load
    lower, higher = data
    definition = dict(name="Offline replay", periods=[lower, higher], live=False, lookback=1,
                      scope=dict(kind="symbols", market=market, symbols=[code]),
                      rules=[dict(left=dict(name="SMA", line="main", params={"period": 3}),
                                  op="gt", right=dict(name="NUMBER", value=0))])
    plan = service.plan(definition)
    try:
        submitted = await service.submit(plan, request_id="offline-replay")
        async with asyncio.timeout(30):
            while True:
                job = service.get("jobs", submitted["id"])
                if job["status"] in TERMINAL_STATUSES:
                    break
                await asyncio.sleep(.05)
        assert job["status"] == "completed" and len(job["results"]) == 2
        assert {r["period"] for r in job["results"] if r["match"]} == set(data)
        again = await service.submit(plan, request_id="offline-replay")
        assert again["id"] == submitted["id"]
        for period, bars in data.items():
            signal = evaluate(data, plan, period, strict=True)[-1]
            assert signal["confirmed"] and signal["match"]
            assert math.isclose(signal["checks"][0]["left"],
                                sum(b["close"] for b in bars[-3:]) / 3, rel_tol=1e-9)

        # The prior lower-period decision must not see the still-open higher bar.
        aligned = dict(plan, periods=[lower], rules=[dict(plan["rules"][0], period=higher)])
        last_two = evaluate(data, aligned, lower, history_limit=2, strict=True)[-2:]
        assert len(last_two) == 2
        for index, decision in zip((-2, -1), last_two):
            assert decision["checks"][0]["left_time"] == data[higher][index]["time"]
        print(market, "scan", {p: len(b) for p, b in data.items()}, "SMA/close alignment OK", flush=True)

        monitor = await service.create_monitor({"plan_id": plan["id"], "backfill": True})
        notify = Notifications(db, path)
        notify.init()
        notify.save(dict(name="offline", url="https://offline.example.test/send",
                         format="form", title_field="title", body_field="desp", enabled=True,
                         monitor_ids=[monitor["id"]], confirmation="confirmed", daily_limit=5))
        row = {"symbol": code, "period": lower}
        points = evaluate(data, plan, lower, strict=True)
        service.record(monitor, plan, row, points)
        notify.collect()
        assert len(notify.records()) == 1 and notify.records()[0]["status"] == "pending"
        # Reopen the database and replay the same close before acknowledging the outbox.
        reopened = ScanService(host, None, database_path=lambda: path)
        reopened.init()
        reopened.record(monitor, plan, row, points)
        notify = Notifications(db, path)
        notify.init(recover=True)
        notify.collect()
        with db() as conn:
            events = conn.execute("SELECT payload FROM scan_events").fetchall()
            assert len(events) == 1 and json.loads(events[0][0])["confirmation"] == "confirmed"
            assert conn.execute("SELECT count(*) FROM scan_checkpoints").fetchone()[0] == 1
        with patch("app.notifications.send_webhook") as local_sink:
            notify.deliver_one()
            notify.deliver_one()
            local_sink.assert_called_once()
            assert local_sink.call_args.args[1]["body"]
        records = notify.records()
        assert len(records) == 1 and records[0]["status"] == "accepted" and records[0]["attempts"] == 1
        print(market, "monitor/checkpoint/replay deduplication/local notification ACK OK", flush=True)
    finally:
        await service.stop()


def main():
    if not __debug__ or set(os.listdir("/sys/class/net")) != {"lo"}:
        raise RuntimeError("run with --network none and assertions enabled")
    with TemporaryDirectory(prefix="offline-scan-") as temp:
        os.environ.update(DB_PATH=f"{temp}/unused.db", TRADING_DATA_DIR=temp,
                          MARKET_DATA_PROVIDER="disabled", BROKER_PROVIDER="disabled",
                          OPEND_HOST="127.0.0.1", MARKET_DATA_ROUTES="{}")
        with closing(sqlite3.connect("file:/snapshot/market.sqlite3?mode=ro&immutable=1",
                                     uri=True)) as source:
            source.row_factory = sqlite3.Row
            source.execute("PRAGMA query_only=1")
            for market, base, higher in [("US", 1, 5), ("CN", 5, 30)]:
                code, data = sample(source, market, base, higher)
                asyncio.run(replay(Path(temp) / f"{market}.sqlite3", market, code, data))


if __name__ == "__main__":
    main()
