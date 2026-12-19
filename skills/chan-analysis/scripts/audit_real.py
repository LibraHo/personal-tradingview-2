#!/usr/bin/env python3
"""Summarize a read-only historical run, including independent cutoff checks."""
import argparse
import csv
import hashlib
import json
from collections import Counter
from pathlib import Path
import subprocess
import sys
import tempfile
from datetime import timedelta

from analyze import MIN, dt
from zoneinfo import ZoneInfo


def invoke(source, arguments, expected=None):
    call = subprocess.run(
        [sys.executable, str(Path(__file__).with_name("analyze.py")), str(source), *arguments],
        text=True, capture_output=True,
    )
    if call.returncode:
        raise SystemExit(call.stderr.strip() or f"analyzer exited {call.returncode}")
    result = json.loads(call.stdout)
    if expected is not None and result["levels"] != expected["levels"]:
        raise SystemExit("withheld-future and as-of analysis differ")
    return result


def check_times(obj, as_of):
    count = 0
    if isinstance(obj, dict):
        event, known = obj.get("event_time"), obj.get("known_time")
        if known is not None:
            assert dt(known, None) <= as_of, f"future confirmation: {known}"
            if event is not None:
                assert dt(event, None) < dt(known, None), (event, known)
            count += 1
        for value in obj.values():
            count += check_times(value, as_of)
    elif isinstance(obj, list):
        count += sum(check_times(value, as_of) for value in obj)
    return count


def audit(path, source_tz, clock_tz, role, anchor, levels, pen):
    args = ["--levels", levels, "--timestamp-role", role, "--clock-tz", clock_tz,
            "--anchor", anchor, "--pen", pen]
    if source_tz:
        args += ["--source-tz", source_tz]
    source_zone = ZoneInfo(source_tz) if source_tz else None
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream)
        fields = reader.fieldnames
        rows = list(reader)
    if len(rows) < 10:
        raise SystemExit("provide at least 10 minute bars for a meaningful replay")
    same_input = invoke(path, args + ["--check-prefixes"])
    pr = {}
    for level, report in same_input["levels"].items():
        runs = report["runs"]
        pr[level] = {
            "closed_bars": report["bars"],
            "runs": len(runs),
            "unclosed_or_incomplete_buckets": report["dropped_incomplete_buckets"],
            "confirmed_prefix_checkpoints": sum(run["prefix_checkpoints"] for run in runs),
            "fractals": sum(len(run["fractals"]) for run in runs),
            "pens": sum(len(run["pens"]) for run in runs),
            "segment_cases": dict(Counter(s["case"] for run in runs for s in run["segments"])),
            "proxy_centers": {
                lens: sum(len(run["lenses"][lens]["centers"]) for run in runs)
                for lens in ("pen_proxy", "segment_proxy")
            },
        }
    cuts = sorted({int(len(rows) * f) for f in (0.1935, 0.4115, 0.7855)})
    confirmation_times_checked = 0
    for n in cuts:
        # With the next bar excluded, do not accidentally count any right-edge aggregate.
        end = dt(rows[n-1]["timestamp"], source_zone) + (MIN if role == "open" else timedelta())
        flags = args + ["--as-of", end.isoformat()]
        masked = invoke(path, flags)
        confirmation_times_checked += check_times(masked["levels"], end)
        with tempfile.TemporaryDirectory() as folder:
            hidden = Path(folder) / "prefix.csv"
            with hidden.open("w", encoding="utf-8", newline="") as stream:
                writer = csv.DictWriter(stream, fieldnames=fields)
                writer.writeheader()
                writer.writerows(rows[:n])
            invoke(hidden, flags, masked)
    return {
        "csv_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "rows": len(rows), "profile": same_input["profile"],
        "first_open": same_input["first_open"], "last_close": same_input["as_of"],
        "withheld_future_prefix_lengths": cuts,
        "cutoff_timestamps_checked": confirmation_times_checked,
        "levels": pr,
        "scope": "structural consistency and information timing, not manual labeling or P&L",
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--source-tz")
    parser.add_argument("--clock-tz", default="America/New_York")
    parser.add_argument("--timestamp-role", choices=("open", "close"), default="open")
    parser.add_argument("--anchor", default="09:30")
    parser.add_argument("--levels", default="1,5,15,30")
    parser.add_argument("--pen", choices=("old", "new"), default="new")
    options = parser.parse_args()
    print(json.dumps(audit(options.input, options.source_tz, options.clock_tz,
                           options.timestamp_role, options.anchor, options.levels, options.pen),
                     ensure_ascii=False, indent=2))
