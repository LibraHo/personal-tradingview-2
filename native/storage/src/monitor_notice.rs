//! Activation notice stored atomically with a new monitor and its profile bindings.
use crate::monitor_clock::{local, market_zone, minutes, stamp};
use chrono::{Datelike, TimeZone};
use chrono_tz::{Asia::Shanghai, Tz};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn beijing(at: f64, zone: Tz, clock: &str, tomorrow: bool) -> Option<(i32, i32, String)> {
    let mut day = local(at, zone)?.date_naive();
    if tomorrow {
        day = day.succ_opt()?
    }
    let bj = Shanghai
        .timestamp_opt(stamp(day, minutes(clock)?, zone)?, 0)
        .single()?;
    Some((
        day.num_days_from_ce(),
        bj.date_naive().num_days_from_ce(),
        bj.format("%H:%M").to_string(),
    ))
}
fn cadence(schedule: &Value, at: f64) -> Option<String> {
    let zone = schedule["timezone"].as_str()?;
    let mut groups: Vec<(Vec<usize>, Vec<String>)> = vec![];
    for time in schedule["times"].as_array()? {
        let (day, bj, clock) = beijing(at, zone.parse().ok()?, time.as_str()?, false)?;
        let mut days = vec![];
        for weekday in schedule["weekdays"].as_array()? {
            days.push((weekday.as_i64()? + i64::from(bj - day)).rem_euclid(7) as usize);
        }
        days.sort_unstable();
        if let Some((_, times)) = groups.iter_mut().find(|(d, _)| d == &days) {
            times.push(clock)
        } else {
            groups.push((days, vec![clock]))
        }
    }
    let mut parts = vec![];
    for (days, mut times) in groups {
        times.sort();
        let names = ["一", "二", "三", "四", "五", "六", "日"];
        let label = days
            .into_iter()
            .map(|d| names[d])
            .collect::<Vec<_>>()
            .join("、");
        parts.push(format!("周{label} {}", times.join("、")));
    }
    let mut text = parts.join("；") + "（北京时间）";
    if zone == "America/New_York" {
        text.push_str("，随美股夏冬令时调整")
    }
    Some(text)
}
fn windows(at: f64, market: &str, ranges: &Value) -> Option<String> {
    let us = market == "US";
    let exchange = market_zone(us);
    let mut tracks_us = false;
    let mut parts = vec![];
    let mut span = |start: &str, end: &str, zone: Tz| -> Option<()> {
        tracks_us |= zone == market_zone(true);
        let (_, a, from) = beijing(at, zone, start, false)?;
        let (_, b, to) = beijing(at, zone, end, end < start)?;
        let overnight = if b > a { "次日 " } else { "" };
        parts.push(format!("{from}–{overnight}{to}"));
        Some(())
    };
    if let Some(rows) = ranges.as_array().filter(|v| !v.is_empty()) {
        for row in rows {
            let zone = row["timezone"]
                .as_str()
                .unwrap_or(exchange.name())
                .parse()
                .ok()?;
            span(row["start"].as_str()?, row["end"].as_str()?, zone)?;
        }
    } else if us {
        span("09:30", "16:00", exchange)?;
    } else {
        span("09:30", "11:30", exchange)?;
        span("13:00", "15:00", exchange)?;
    }
    Some(format!(
        "{} {}{}",
        if us { "美股" } else { "A 股" },
        parts.join("、"),
        if tracks_us {
            "（随夏冬令时调整）"
        } else {
            ""
        }
    ))
}
fn markets(scope: &Value) -> Option<BTreeSet<&'static str>> {
    match scope["market"].as_str() {
        Some("CN") => return Some(["CN"].into()),
        Some("US") => return Some(["US"].into()),
        _ => {}
    }
    let mut selected = BTreeSet::new();
    match scope["kind"].as_str() {
        Some("symbols" | "members") => {
            for symbol in scope["symbols"].as_array()? {
                selected.insert(if symbol.as_str()?.starts_with("US.") {
                    "US"
                } else {
                    "CN"
                });
            }
        }
        Some("groups") => {
            for group in scope["groups"].as_array()? {
                selected.insert(match group.as_str()?.split(':').next()? {
                    "CN" => "CN",
                    "US" => "US",
                    _ => return Some(["CN", "US"].into()),
                });
            }
        }
        _ => {}
    }
    Some(if selected.is_empty() {
        ["CN", "US"].into()
    } else {
        selected
    })
}

pub fn message(monitor: &Value) -> Option<Value> {
    let plan = &monitor["plan"];
    let periods = plan["periods"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?
        .join("、");
    let at = monitor["activated_at"].as_f64()?;
    let checking = if monitor["schedule"].is_null() {
        format!("每 {} 秒", monitor["interval_seconds"].as_u64()?)
    } else {
        cadence(&monitor["schedule"], at)?
    };
    let mut labels = vec![];
    for market in markets(&plan["scope"])? {
        labels.push(windows(at, market, &monitor["session_windows"][market])?);
    }
    let validity = &monitor["validity"];
    let lifetime = match validity["mode"].as_str()? {
        "once" => "一次性，首次命中后失效".into(),
        "until" => {
            let end = local(validity["expires_at"].as_f64()?, Shanghai)?;
            format!("至 {}（北京时间）", end.format("%Y-%m-%d %H:%M"))
        }
        _ => "一直有效".to_owned(),
    };
    Some(
        json!({"title":"NAS Market · 盯盘已启动","body":format!("监控：{}\n周期：{periods}\n检查频率：{checking}\n检查时段（北京时间）：{}\n有效期：{lifetime}",monitor["name"].as_str()?,labels.join(" / "))}),
    )
}
