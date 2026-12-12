//! Trading day projection shared by chart clients. Only the provider's published
//! calendar can create slots. No inferred sessions on missing dates.
use chrono::{Datelike, Duration, NaiveDate, TimeZone};
use chrono_tz::{America::New_York, Asia::Shanghai, Tz};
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

pub fn spans(
    cn: bool,
    morning: bool,
    afternoon: bool,
    all: bool,
    extended: bool,
) -> Vec<(i64, i64)> {
    let mut spans = Vec::with_capacity(4);
    if cn {
        if !afternoon {
            spans.push((570, 690))
        }
        if !morning {
            spans.push((780, 900))
        }
    } else {
        let close = if morning { 780 } else { 960 };
        if all {
            spans.push((-240, 240))
        }
        if all || extended {
            spans.push((240, 570))
        }
        spans.push((570, close));
        if all || extended {
            spans.push((close, 1200))
        }
    }
    spans
}

pub fn project(
    calendar: &BTreeMap<NaiveDate, String>,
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
        for (opening, closing) in spans(
            market == "CN",
            kind == "MORNING",
            kind == "AFTERNOON",
            mode == "all",
            mode == "extended",
        ) {
            add_span(opening, closing)?;
        }
        // Finish the final session even when it takes the grid past the slot limit.
        if times.len() >= 2400 {
            break;
        }
    }
    Some(times)
}
