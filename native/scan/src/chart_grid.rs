//! Project chart slots using only sessions published by the selected feed.
use chrono::{Datelike, Duration, NaiveDate, TimeZone};
use chrono_tz::{America::New_York, Asia::Shanghai, Tz};
use pyo3::{prelude::*, types::PyDict};
use std::collections::BTreeMap;

fn timestamp(day: NaiveDate, minute: i64, zone: Tz) -> Option<i64> {
    let wall_time = day
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(Duration::minutes(minute))?;
    Some(zone.from_local_datetime(&wall_time).earliest()?.timestamp())
}

fn group(day: NaiveDate, period: &str) -> (i32, u32) {
    match period {
        "1w" => (day.iso_week().year(), day.iso_week().week()),
        "1mo" => (day.year(), day.month()),
        _ => (day.year(), day.ordinal()),
    }
}

#[pyfunction]
pub fn chart_grid(
    days: &Bound<'_, PyDict>,
    market: &str,
    period: &str,
    mode: &str,
    label: &str,
    anchor: &str,
) -> Option<Vec<i64>> {
    let zone = match market {
        "US" => New_York,
        "CN" => Shanghai,
        _ => return None,
    };
    let anchor = NaiveDate::parse_from_str(anchor, "%Y-%m-%d").ok()?;
    let minutes = match period {
        "1m" | "5m" | "15m" | "30m" | "60m" | "120m" | "240m"
            if !(market == "CN" && period == "240m") =>
        {
            Some(period.strip_suffix('m')?.parse::<i64>().ok()?)
        }
        "1d" | "1w" | "1mo" | "240m" => None,
        _ => return None,
    };
    let mut calendar = BTreeMap::new();
    for (key, value) in days.iter() {
        let iso = key.extract::<String>().ok()?;
        let day = NaiveDate::parse_from_str(&iso, "%Y-%m-%d").ok()?;
        // Python accepts additional ISO spellings and sorts original keys lexically.
        if day.to_string() != iso || !(1970..2102).contains(&day.year()) {
            return None;
        }
        calendar.insert(day, value.extract::<String>().ok()?);
    }
    let mut times = Vec::new();
    let mut previous = group(anchor, period);
    for (day, kind) in calendar.range(anchor..) {
        if !matches!(kind.as_str(), "WHOLE" | "MORNING" | "AFTERNOON") {
            continue;
        }
        let Some(width) = minutes else {
            let current = group(*day, period);
            if current != previous {
                times.push(timestamp(*day, 0, zone)?);
                previous = current;
            }
            continue;
        };
        let mut add_span = |open, close| -> Option<()> {
            let mut slot = timestamp(*day, open, zone)?;
            let stop = timestamp(*day, close, zone)?;
            while slot < stop {
                times.push(if label == "end" {
                    (slot + width * 60).min(stop)
                } else {
                    slot
                });
                slot += width * 60;
            }
            Some(())
        };
        if market == "CN" {
            if kind != "AFTERNOON" {
                add_span(570, 690)?;
            }
            if kind != "MORNING" {
                add_span(780, 900)?;
            }
        } else {
            let close = if kind == "MORNING" { 780 } else { 960 };
            if mode == "all" {
                add_span(-240, 240)?;
            }
            let extended = matches!(mode, "extended" | "all");
            if extended {
                add_span(240, 570)?;
            }
            add_span(570, close)?;
            if extended {
                add_span(close, 1200)?;
            }
        }
        // Finish the final session even when it takes the grid past the slot limit.
        if times.len() >= 2400 {
            break;
        }
    }
    Some(times)
}
