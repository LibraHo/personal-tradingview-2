//! Bind the common exchange clock to scheduler models.
use chrono::{Datelike, Duration};
use chrono_tz::Tz;
use nas_market_storage::monitor_clock::{self as clock, market_zone, minutes, Span, Window};
pub(super) use nas_market_storage::monitor_clock::{local, segments, stamp};
use pyo3::{prelude::*, types::PyDict};
fn user_spans(custom: Option<Bound<'_, PyAny>>, us: bool) -> Option<(Tz, Vec<Span>)> {
    let zone = market_zone(us);
    let default = clock::default_spans(us);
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
    clock::windows(
        market,
        now,
        kind,
        previous_close,
        close_slot,
        select,
        |us| {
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
            user_spans(custom, us)
        },
    )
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
    let days = field("weekdays")?.extract::<Vec<u32>>().ok()?;
    let times = field("times")?.extract::<Vec<String>>().ok()?;
    let custom = monitor.get_item("session_windows").ok()?;
    clock::fixed(
        market,
        now,
        kind,
        &name,
        &days,
        times,
        custom.is_none(),
        |us| {
            let windows = match custom {
                Some(map) if map.is_truthy().ok()? => {
                    Some(map.call_method1("get", (market,)).ok()?)
                }
                _ => None,
            };
            user_spans(windows, us)
        },
    )
}
