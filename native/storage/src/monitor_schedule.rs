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
