//! Read-only schedule projection. Only the live scheduler can fill its calendar.
//! Collect unique market days first so a list needs at most one cache lookup.
use crate::monitor_clock::{self as clock, market_zone, minutes, Span};
use chrono::Timelike;
use chrono_tz::Tz;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Day = (&'static str, String);
const KINDS: [&str; 3] = ["WHOLE", "MORNING", "AFTERNOON"];

pub enum Schedule {
    Paused,
    Waiting,
    Windows(Vec<(Day, [bool; 3])>),
}

fn spans(row: &Value, market: &str, us: bool) -> Option<(Tz, Vec<Span>)> {
    let zone = market_zone(us);
    let items = &row["session_windows"][market];
    if items.is_null() || items.as_array()?.is_empty() {
        return Some((zone, clock::default_spans(us)));
    }
    let tz = items[0]
        .get("timezone")
        .map_or(Some(zone), |v| v.as_str()?.parse().ok())?;
    let spans = items
        .as_array()?
        .iter()
        .map(|item| {
            Some((
                minutes(item["start"].as_str()?)?,
                minutes(item["end"].as_str()?)?,
                item["basis"] == "close",
            ))
        })
        .collect::<Option<_>>()?;
    Some((tz, spans))
}

impl Schedule {
    pub fn project(row: &Value, markets: &BTreeSet<&'static str>, now: f64) -> Option<Self> {
        if !row["enabled"].as_bool().unwrap_or(false) {
            return Some(Self::Paused);
        }
        if markets.is_empty() {
            return Some(Self::Waiting);
        }
        let fixed = row
            .get("schedule")
            .filter(|s| s.as_object().is_some_and(|o| !o.is_empty()));
        let mut windows = Vec::new();
        for &market in markets {
            let us = market == "US";
            let at = clock::local(now, market_zone(us))?;
            let boundary = fixed.is_some() && us && (at.hour(), at.minute()) == (20, 0);
            // At 20:00 ET both a closing slot and the next overnight session can be eligible.
            for &previous in if boundary {
                &[true, false][..]
            } else {
                &[false][..]
            } {
                let mut eligible = [false; 3];
                let mut day = None;
                for (i, kind) in KINDS.iter().enumerate() {
                    let params = |us| spans(row, market, us);
                    let closing = if let Some(s) = fixed {
                        let days: Vec<u32> = serde_json::from_value(s["weekdays"].clone()).ok()?;
                        let times = serde_json::from_value(s["times"].clone()).ok()?;
                        clock::fixed(
                            market,
                            now,
                            Some(kind),
                            s["timezone"].as_str()?,
                            &days,
                            times,
                            row.get("session_windows").is_none(),
                            params,
                        )?
                    } else {
                        false
                    };
                    let active =
                        clock::windows(market, now, Some(kind), previous, closing, true, params)?;
                    if let Some(w) = active.first() {
                        eligible[i] = true;
                        day.get_or_insert_with(|| w.3.clone());
                    }
                }
                if let Some(day) = day {
                    windows.push(((market, day), eligible))
                }
            }
        }
        Some(Self::Windows(windows))
    }
    pub fn days(&self, days: &mut BTreeSet<Day>) {
        if let Self::Windows(windows) = self {
            days.extend(windows.iter().map(|(key, _)| key.clone()))
        }
    }
    /// Missing or stale cache entries are pending. A cached empty day is a holiday.
    pub fn state(&self, calendar: &BTreeMap<Day, String>) -> &'static str {
        let windows = match self {
            Self::Paused => return "paused",
            Self::Waiting => return "waiting",
            Self::Windows(w) => w,
        };
        let mut state = "outside_session";
        for (day, eligible) in windows {
            match calendar.get(day).map(String::as_str) {
                None => state = "calendar_pending",
                Some("") if state != "calendar_pending" => state = "market_closed",
                Some(kind)
                    if KINDS
                        .iter()
                        .position(|&k| k == kind)
                        .is_some_and(|i| eligible[i]) =>
                {
                    return "waiting"
                }
                _ => {}
            }
        }
        state
    }
}

/// Accept canonical HH:MM from the browser. The compatibility adapter handles
/// older clock strings using Unicode decimal digits and OS-only timezone aliases.
fn minute(value: &Value) -> Option<i64> {
    let s = value.as_str()?;
    if !matches!(
        s.as_bytes(),
        [b'0'..=b'2', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
    ) {
        return None;
    }
    minutes(s)
}

pub fn normalize_schedule(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    if value["kind"] != "daily" {
        return None;
    }
    let times = value["times"]
        .as_array()
        .filter(|t| (1..=24).contains(&t.len()))?;
    let mut sorted = BTreeSet::new();
    for time in times {
        minute(time)?;
        sorted.insert(time.as_str()?);
    }
    let mut weekdays = BTreeSet::new();
    if let Some(days) = value.get("weekdays") {
        for day in days.as_array()? {
            weekdays.insert(day.as_u64().filter(|&n| n < 7)?);
        }
        if weekdays.is_empty() {
            return None;
        }
    } else {
        weekdays.extend(0..=4)
    }
    let zone = value
        .get("timezone")
        .map_or(Some("Asia/Shanghai"), Value::as_str)?;
    zone.parse::<Tz>().ok()?;
    Some(serde_json::json!({"kind":"daily","times":sorted,"weekdays":weekdays,"timezone":zone}))
}

pub fn normalize_windows(value: &Value) -> Option<Value> {
    let mut result = serde_json::json!({});
    if value.is_null() {
        return Some(result);
    }
    for (market, windows) in value.as_object()? {
        let us = match market.as_str() {
            "US" => true,
            "CN" => false,
            _ => return None,
        };
        let exchange = market_zone(us).name();
        let mut common = None;
        let mut used = [vec![], vec![]];
        let mut sorted = vec![];
        for window in windows.as_array().filter(|v| (1..=8).contains(&v.len()))? {
            if window
                .as_object()?
                .keys()
                .any(|key| !matches!(key.as_str(), "start" | "end" | "timezone" | "basis"))
            {
                return None;
            }
            let (start, end) = (minute(&window["start"])?, minute(&window["end"])?);
            let zone = window
                .get("timezone")
                .map_or(Some(exchange), Value::as_str)?;
            if (zone != exchange && zone != "Asia/Shanghai")
                || common.replace(zone).is_some_and(|z| z != zone)
            {
                return None;
            }
            let review = window.get("basis").is_some();
            if review && (us || window["basis"] != "close" || start < 900) {
                return None;
            }
            if start == end || (!us && start > end) {
                return None;
            }
            if !us && !review && !(start < 690 && end > 570 || start < 900 && end > 780) {
                return None;
            }
            let spans = &mut used[usize::from(review)];
            let parts = if start < end {
                vec![(start, end)]
            } else {
                vec![(start, 1440), (0, end)]
            };
            for (x, y) in parts {
                if spans.iter().any(|&(a, b)| x.max(a) < y.min(b)) {
                    return None;
                }
                spans.push((x, y));
            }
            sorted.push((start, window.clone()));
        }
        sorted.sort_by_key(|v| v.0);
        result[market] = Value::Array(sorted.into_iter().map(|v| v.1).collect());
    }
    Some(result)
}

/// The listing, editing and job resume paths must agree at the expiry instant.
pub fn validity_status(row: &Value, now: f64) -> Option<&'static str> {
    if row["validity"].is_null() {
        return Some("active");
    }
    let validity = &row["validity"];
    let fields = validity.as_object()?.len();
    let status = match validity["mode"].as_str()? {
        "once"
            if fields == 1
                && row["triggered_event_id"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()) =>
        {
            "triggered"
        }
        "always" | "once" if fields == 1 => "active",
        "until" if fields == 2 => {
            let expires = validity["expires_at"]
                .as_i64()
                .filter(|n| (1..=253402271999).contains(n))?;
            if expires as f64 <= now {
                "expired"
            } else {
                "active"
            }
        }
        _ => return None,
    };
    Some(status)
}
