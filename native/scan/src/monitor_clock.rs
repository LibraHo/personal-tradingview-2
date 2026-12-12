//! Bind the common exchange clock to scheduler models.
use crate::session_compat::{monitor_os_fixed, monitor_os_slot, monitor_os_windows};
use chrono::{Datelike, Duration};
use chrono_tz::Tz;
use nas_market_storage::monitor_clock::{self as clock, market_zone, minutes, Span, Window};
pub(super) use nas_market_storage::monitor_clock::{local, segments, stamp};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString},
};

pub(super) fn choose_slot(
    previous: Option<f64>,
    slot: f64,
    now: f64,
    upcoming: bool,
) -> Option<f64> {
    if upcoming && slot > now {
        Some(previous.map_or(slot, |old| old.min(slot)))
    } else if !upcoming && slot <= now {
        Some(previous.map_or(slot, |old| old.max(slot)))
    } else {
        previous
    }
}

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
            found = choose_slot(found, slot, now, upcoming);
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
    let Some(schedule) = monitor.get_item("schedule").ok()? else {
        return Some(false);
    };
    if !schedule.is_truthy().ok()? {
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

type Obj<'py> = Bound<'py, PyAny>;

// None means unsupported input, not a negative result. Custom mappings retain
// their Python lookup and error semantics on the ZoneInfo path.
fn native_clock<T>(
    enabled: bool,
    monitor: &Obj<'_>,
    market: &Obj<'_>,
    kind: &Obj<'_>,
    evaluate: impl FnOnce(&Bound<'_, PyDict>, &str, Option<&str>) -> Option<T>,
) -> Option<T> {
    if !enabled {
        return None;
    }
    let monitor = monitor.downcast_exact::<PyDict>().ok()?;
    let market = market
        .downcast_exact::<PyString>()
        .ok()?
        .extract::<String>()
        .ok()?;
    let kind = if kind.is_none() {
        None
    } else {
        Some(
            kind.downcast_exact::<PyString>()
                .ok()?
                .extract::<String>()
                .ok()?,
        )
    };
    evaluate(monitor, &market, kind.as_deref())
}

#[pyfunction]
pub fn session_close_for<'py>(
    mode: &Obj<'py>,
    regular_close: &Obj<'py>,
    period: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    // US intraday bars continue into after-hours; daily bars use the close.
    if mode.eq("regular")? || !period.call_method1("endswith", ("m",))?.is_truthy()? {
        Ok(regular_close.clone())
    } else {
        Ok(mode.py().None().into_bound(mode.py()))
    }
}

#[pyfunction]
pub fn session_windows<'py>(
    monitor: &Obj<'py>,
    market: &Obj<'py>,
    now: f64,
    kind: &Obj<'py>,
    previous_close: bool,
    close_slot: bool,
    select: bool,
    zones: &Obj<'py>,
    window: &Obj<'py>,
    enabled: bool,
) -> PyResult<Obj<'py>> {
    let rows = match native_clock(enabled, monitor, market, kind, |m, code, day| {
        monitor_windows(m, code, now, day, previous_close, close_slot, select)
    }) {
        Some(rows) => rows,
        None => monitor_os_windows(
            monitor,
            market,
            now,
            kind,
            previous_close,
            close_slot,
            select,
            zones,
        )?,
    };
    let py = monitor.py();
    if select {
        return match rows.into_iter().next() {
            Some(row) => window.call1(row),
            None => Ok(py.None().into_bound(py)),
        };
    }
    let windows = PyList::empty(py);
    for row in rows {
        windows.append(window.call1(row)?)?;
    }
    Ok(windows.into_any())
}

#[pyfunction]
pub fn session_fixed(
    monitor: &Obj<'_>,
    market: &Obj<'_>,
    now: f64,
    kind: &Obj<'_>,
    zones: &Obj<'_>,
    enabled: bool,
) -> PyResult<bool> {
    match native_clock(enabled, monitor, market, kind, |m, code, day| {
        monitor_fixed(m, code, now, day)
    }) {
        Some(result) => Ok(result),
        None => monitor_os_fixed(monitor, market, now, kind, zones),
    }
}

#[pyfunction]
pub fn session_slot(
    schedule: &Obj<'_>,
    now: f64,
    upcoming: bool,
    enabled: bool,
) -> PyResult<Option<f64>> {
    if enabled {
        if let Ok(config) = schedule.downcast_exact::<PyDict>() {
            if let Some((slot,)) = monitor_slot(config, now, upcoming) {
                return Ok(slot);
            }
        }
    }
    monitor_os_slot(schedule, now, upcoming)
}
