//! Exchange-day monitoring windows and recurring operator schedules.
use crate::calendar::{market_zone, wall_timestamp};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike};
use chrono_tz::Tz;
use pyo3::{prelude::*, types::PyDict};

type Segment = (i64, i64, &'static str);
type Span = (i64, i64, bool);
type Window = (f64, f64, &'static str, String, f64, Option<f64>);

pub(super) fn local(now: f64, zone: Tz) -> Option<DateTime<Tz>> {
    if !now.is_finite() {
        return None;
    }
    // datetime.fromtimestamp rounds the fractional second to microseconds.
    let mut seconds = now.trunc() as i64;
    let us = (now.fract() * 1e6).round_ties_even() as i64;
    seconds = seconds.checked_add(us.div_euclid(1_000_000))?;
    let dt = zone
        .timestamp_opt(seconds, (us.rem_euclid(1_000_000) * 1000) as u32)
        .single()?;
    (1..=9999).contains(&dt.year()).then_some(dt)
}

pub(super) fn stamp(date: NaiveDate, minutes: i64, zone: Tz) -> Option<i64> {
    let wall = date
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(Duration::try_minutes(minutes)?)?;
    wall_timestamp(zone, wall)
}
pub(super) fn segments(us: bool, kind: &str) -> Vec<Segment> {
    if !matches!(kind, "WHOLE" | "MORNING" | "AFTERNOON") {
        return vec![];
    }
    if us {
        let close = if kind == "MORNING" { 780 } else { 960 };
        vec![
            (-240, 240, "all"),
            (240, 570, "extended"),
            (570, close, "regular"),
            (close, if close == 780 { 1020 } else { 1200 }, "extended"),
        ]
    } else {
        [(570, 690, "regular"), (780, 900, "regular")]
            .into_iter()
            .filter(|&(a, _, _)| match kind {
                "MORNING" => a < 780,
                "AFTERNOON" => a >= 780,
                _ => true,
            })
            .collect()
    }
}

fn minutes(raw: &str) -> Option<i64> {
    let (h, m) = raw.split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(60 * h + m)
}

fn user_spans(custom: Option<Bound<'_, PyAny>>, us: bool) -> Option<(Tz, Vec<Span>)> {
    let zone = market_zone(us);
    let default = if us {
        vec![(570, 960, false)]
    } else {
        vec![(570, 690, false), (780, 900, false)]
    };
    let Some(items) = custom else {
        return Some((zone, default));
    };
    if !items.is_truthy().ok()? {
        return Some((zone, default));
    }
    let first = items.get_item(0).ok()?;
    let timezone = first
        .call_method1("get", ("timezone", zone.name()))
        .ok()?
        .extract::<String>()
        .ok()?
        .parse()
        .ok()?;
    let mut spans = Vec::new();
    for item in items.try_iter().ok()? {
        let item = item.ok()?;
        let start = minutes(&item.get_item("start").ok()?.extract::<String>().ok()?)?;
        let end = minutes(&item.get_item("end").ok()?.extract::<String>().ok()?)?;
        let review = item
            .call_method1("get", ("basis",))
            .ok()?
            .eq("close")
            .ok()?;
        spans.push((start, end, review));
    }
    Some((timezone, spans))
}

#[pyfunction]
#[pyo3(signature=(monitor,market,now,kind,previous_close,close_slot,select))]
pub fn monitor_windows(
    monitor: &Bound<'_, PyDict>,
    market: &str,
    now: f64,
    kind: Option<&str>,
    previous_close: bool,
    close_slot: bool,
    select: bool,
) -> Option<Vec<Window>> {
    if !matches!(market, "US" | "CN") {
        return None;
    }
    let us = market == "US";
    let zone = market_zone(us);
    let at = local(if previous_close { now - 60. } else { now }, zone)?;
    let mut trade = at.date_naive();
    if us && at.hour() >= 20 {
        trade = trade.succ_opt()?
    }
    let segments = segments(us, kind.unwrap_or(""));
    if trade.weekday().num_days_from_monday() >= 5 || segments.is_empty() {
        return Some(vec![]);
    }
    let custom = monitor
        .get_item("session_windows")
        .ok()?
        .filter(|v| !v.is_none());
    let custom = match custom {
        Some(mapping) if mapping.is_truthy().ok()? => {
            Some(mapping.call_method1("get", (market,)).ok()?)
        }
        _ => None,
    };
    let (timezone, spans) = user_spans(custom, us)?;
    let regular_end = segments
        .iter()
        .filter(|s| s.2 == "regular")
        .map(|s| s.1)
        .max()?;
    let close = stamp(trade, regular_end, zone)?;
    let mut sessions = Vec::new();
    for (a, b, mode) in segments {
        sessions.push((stamp(trade, a, zone)?, stamp(trade, b, zone)?, mode));
    }
    let local_day = |utc| {
        timezone
            .timestamp_opt(utc, 0)
            .single()
            .map(|t| t.date_naive())
    };
    let first = local_day(sessions.first()?.0)?.pred_opt()?;
    let last = local_day(sessions.last()?.1)?;
    let mut result = Vec::new();
    let mut push = |a: i64, b: i64, mode: &'static str, regular: Option<i64>| {
        result.push((
            a as f64,
            b as f64,
            mode,
            trade.to_string(),
            b as f64,
            regular.map(|x| x as f64),
        ));
    };
    for (start, end, review) in spans {
        if review {
            push(
                stamp(trade, start.max(regular_end), zone)?,
                stamp(trade, end, zone)?,
                "regular",
                Some(close),
            );
            continue;
        }
        let mut date = first;
        while date <= last {
            let a = stamp(date, start, timezone)?;
            let b = stamp(date, if end < start { end + 1440 } else { end }, timezone)?;
            for &(open, shut, mode) in &sessions {
                if us && timezone == zone && mode != "regular" && (start, end) == (570, 960) {
                    continue;
                }
                let (from, to) = (a.max(open), b.min(shut));
                if from < to {
                    push(
                        from,
                        to,
                        mode,
                        (mode == "extended" && open == close).then_some(close),
                    )
                }
            }
            date = date.succ_opt()?;
        }
    }
    if select {
        if close_slot {
            if let Some(w) = result.iter_mut().find(|w| w.1 <= now && now < w.1 + 60.) {
                w.4 = w.1 + 60.;
                return Some(vec![w.clone()]);
            }
        }
        return Some(
            result
                .into_iter()
                .find(|w| w.0 <= now && now < w.1)
                .into_iter()
                .collect(),
        );
    }
    Some(result)
}

#[pyfunction]
pub fn monitor_slot(
    schedule: &Bound<'_, PyDict>,
    now: f64,
    upcoming: bool,
) -> Option<(Option<f64>,)> {
    let field = |k| schedule.get_item(k).ok().flatten();
    let zone = field("timezone")?
        .extract::<String>()
        .ok()?
        .parse::<Tz>()
        .ok()?;
    let date = local(now, zone)?.date_naive();
    let weekdays = field("weekdays")?.extract::<Vec<u32>>().ok()?;
    let items = field("times")?.extract::<Vec<String>>().ok()?;
    if items
        .iter()
        .any(|s| s.len() != 5 || s.as_bytes()[2] != b':')
    {
        return None;
    }
    let clocks: Vec<i64> = items.iter().map(|s| minutes(s)).collect::<Option<_>>()?;
    for days in 0..if upcoming { 8 } else { 1 } {
        let day = date.checked_add_signed(Duration::days(days))?;
        if !weekdays.contains(&day.weekday().num_days_from_monday()) {
            continue;
        }
        let mut found: Option<f64> = None;
        for &minute in &clocks {
            let slot = stamp(day, minute, zone)? as f64;
            if upcoming && slot > now {
                found = Some(found.map_or(slot, |v| v.min(slot)))
            }
            if !upcoming && slot <= now {
                found = Some(found.map_or(slot, |v| v.max(slot)))
            }
        }
        if found.is_some() {
            return Some((found,));
        }
    }
    Some((None,))
}

#[pyfunction]
pub fn monitor_fixed(
    monitor: &Bound<'_, PyDict>,
    market: &str,
    now: f64,
    kind: Option<&str>,
) -> Option<bool> {
    let schedule = monitor.get_item("schedule").ok()?;
    let Some(schedule) = schedule.filter(|s| s.is_truthy().unwrap_or(false)) else {
        return Some(false);
    };
    let field = |key| schedule.get_item(key).ok();
    let name = field("timezone")?.extract::<String>().ok()?;
    let current = local(now, name.parse().ok()?)?;
    let days = field("weekdays")?.extract::<Vec<u32>>().ok()?;
    if !days.contains(&current.weekday().num_days_from_monday()) {
        return Some(false);
    }
    let mut times = field("times")?.extract::<Vec<String>>().ok()?;
    let us = match market {
        "US" => true,
        "CN" => false,
        _ => return None,
    };
    if name == market_zone(us).name() {
        let (close, legacy, half) = if us {
            ("16:00", "16:05", "13:00")
        } else {
            ("15:00", "15:05", "11:30")
        };
        let custom = monitor.get_item("session_windows").ok()?;
        if custom.is_none() {
            for t in &mut times {
                if t == legacy {
                    *t = close.into()
                }
            }
        }
        if kind == Some("MORNING") && times.iter().any(|t| t == close) {
            let windows = match custom {
                Some(map) if map.is_truthy().ok()? => {
                    Some(map.call_method1("get", (market,)).ok()?)
                }
                _ => None,
            };
            let (zone, spans) = user_spans(windows, us)?;
            let mut spans: Vec<_> = spans.into_iter().map(|(a, b, _)| (a, b)).collect();
            spans.sort_unstable();
            let regular = if us {
                spans == [(570, 960)]
            } else {
                spans == [(570, 690), (780, 900)]
            };
            if zone == market_zone(us) && regular {
                for t in &mut times {
                    if t == close {
                        *t = half.into()
                    }
                }
            }
        }
    }
    let target = format!("{:02}:{:02}", current.hour(), current.minute());
    Some(times.contains(&target))
}
