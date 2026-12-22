//! Offline prefix audit. Input: ascending, closed bars in headerless CSV,
//! timestamp,open,high,low,close[,volume,...]. Timestamp units are opaque.
//! Output never includes instrument IDs, prices, timestamps or raw records.
use nas_market_chan::{analyze, Row, Session, PROFILE};
use serde_json::{json, Value};
use std::io::{self, BufRead};

fn parse(line: &str) -> Option<Row> {
    let mut x = line.trim().split(',').map(str::trim);
    let time = x.next()?.parse().ok()?;
    let open = x.next()?.parse().ok()?;
    let high = x.next()?.parse().ok()?;
    let low = x.next()?.parse().ok()?;
    let close = x.next()?.parse().ok()?;
    let volume = match x.next() {
        None | Some("") => None,
        Some(v) => Some(v.parse().ok()?),
    };
    Some((time, open, high, low, close, volume))
}

fn known(v: &Value, t: i64) -> bool {
    v["known_bar"].as_i64().is_some_and(|x| x <= t)
}

fn check_centers(full: &Value, now: &Value, t: i64) {
    let current = now["centers"].as_array().unwrap();
    let mut n = 0;
    for c in full["centers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| known(v, t))
    {
        let x = &current[n];
        for field in [
            "origin_time",
            "known_bar",
            "formed_bar",
            "low",
            "high",
            "seed_dd",
            "seed_gg",
        ] {
            assert!(c[field] == x[field], "center changed");
        }
        let updates = c["updates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| known(v, t));
        assert!(
            updates.eq(x["updates"].as_array().unwrap()),
            "center envelope changed"
        );
        if known(&c["exit"], t) {
            assert!(c["exit"] == x["exit"], "exit changed")
        } else {
            assert!(x["exit"].is_null(), "premature exit")
        }
        n += 1;
    }
    assert!(n == current.len(), "center count mismatch");
}

fn main() -> Result<(), &'static str> {
    let r: Vec<Row> = io::stdin()
        .lock()
        .lines()
        .map(|l| parse(&l.map_err(|_| "read failed")?).ok_or("invalid CSV"))
        .collect::<Result<_, _>>()?;
    if r.is_empty() || r.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err("empty or unordered sample");
    }
    let (mut count, mut events, mut nseg) = (0, 0, 0);
    for sample in r.chunks(319) {
        let mut s = Session::default();
        let mut scanner = Session::default();
        let full = analyze(sample);
        if !full["error"].is_null() {
            return Err("invalid closed bars");
        }
        events += full["signals"].as_array().unwrap().len();
        nseg += full["segments"].as_array().unwrap().len();
        for i in 1..=sample.len() {
            let t = sample[i - 1].0;
            let prefix = &sample[..i];
            let value = s.update(prefix);
            assert!(value["profile"] == PROFILE, "unexpected profile");
            assert!(value == analyze(prefix), "batch mismatch");
            assert!(
                value["signals"] == Value::Array(scanner.signals(prefix)),
                "scanner mismatch"
            );
            for key in ["pens", "segments", "fractals", "divergences"] {
                let at = full[key].as_array().unwrap().iter().filter(|v| known(v, t));
                assert!(
                    at.eq(value[key].as_array().unwrap()),
                    "prefix mismatch in {key}"
                );
            }
            let mut filtered: Vec<_> = full["signals"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| known(v, t))
                .cloned()
                .collect();
            for item in &mut filtered {
                if item["invalidated_at"].as_i64().is_some_and(|x| x > t) {
                    item["invalidated_at"] = Value::Null;
                    item["state"] = "confirmed".into();
                }
            }
            assert!(
                value["signals"].as_array().unwrap() == &filtered,
                "signal mismatch"
            );
            check_centers(&full, &value, t);
            let mut levels = 0;
            for level in full["levels"].as_array().unwrap() {
                let at = level["segments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|v| known(v, t))
                    .peekable();
                if at.clone().peek().is_none() {
                    break;
                }
                let current = &value["levels"][levels];
                assert!(
                    at.eq(current["segments"].as_array().unwrap()),
                    "higher segment mismatch"
                );
                check_centers(level, current, t);
                levels += 1;
            }
            assert!(
                value["levels"].as_array().unwrap().len() == levels,
                "level count mismatch"
            );
            count += 1;
        }
    }
    println!(
        "{}",
        json!({"prefixes":count,"signals":events,"segments":nseg,"window":319,"profile":PROFILE})
    );
    Ok(())
}
