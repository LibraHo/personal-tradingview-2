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

fn spans(cn: bool, morning: bool, afternoon: bool, all: bool, extended: bool) -> Vec<(i64, i64)> {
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

fn date_group<'py>(
    day: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = day.py();
    if period.eq("1w")? {
        return day
            .call_method0("isocalendar")?
            .get_item(py.import("builtins")?.call_method1("slice", (2,))?);
    }
    if period.eq("1mo")? {
        return Ok((day.getattr("year")?, day.getattr("month")?)
            .into_pyobject(py)?
            .into_any());
    }
    Ok(day.clone())
}
#[pyfunction]
pub fn market_chart_grid<'py>(
    py: Python<'py>,
    days: &Bound<'py, PyAny>,
    market: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    mode: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
    anchor: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    let date = py.import("datetime")?;
    let date_type = date.getattr("date")?;
    let string = |v: &Bound<'_, PyAny>| {
        v.downcast_exact::<pyo3::types::PyString>()
            .ok()?
            .extract::<String>()
            .ok()
    };
    if let (Ok(calendar), Some(m), Some(p), Some(mode), Some(label)) = (
        days.downcast_exact::<PyDict>(),
        string(market),
        string(period),
        string(mode),
        string(label),
    ) {
        if anchor.get_type().is(&date_type) {
            if let Some(slots) = chart_grid(
                calendar,
                &m,
                &p,
                &mode,
                &label,
                &anchor.call_method0("isoformat")?.extract::<String>()?,
            ) {
                return pyo3::types::PyList::new(py, slots);
            }
        }
    }
    let built = py.import("builtins")?;
    let zone = py.import("zoneinfo")?.call_method1(
        "ZoneInfo",
        (if market.eq("US")? {
            "America/New_York"
        } else {
            "Asia/Shanghai"
        },),
    )?;
    let intraday = period.call_method1("endswith", ("m",))?.is_truthy()?
        && !(market.eq("CN")? && period.eq("240m")?);
    let times = pyo3::types::PyList::empty(py);
    let mut last = py.None().into_bound(py);
    let midnight = date.getattr("time")?.getattr("min")?;
    for entry in built
        .call_method1("sorted", (days.call_method0("items")?,))?
        .try_iter()?
    {
        let pair = entry?;
        let day = date_type.call_method1("fromisoformat", (pair.get_item(0)?,))?;
        let kind = pair.get_item(1)?;
        if day.lt(anchor)? || !(kind.eq("WHOLE")? || kind.eq("MORNING")? || kind.eq("AFTERNOON")?) {
            continue;
        }
        let combine = || {
            date.getattr("datetime")?
                .call_method1("combine", (&day, &midnight, &zone))
        };
        if !intraday {
            let group = date_group(&day, period)?;
            if group.ne(date_group(anchor, period)?)? && group.ne(&last)? {
                times
                    .append(built.call_method1("int", (combine()?.call_method0("timestamp")?,))?)?;
            }
            last = group;
            continue;
        }
        let start = combine()?;
        let cn = market.eq("CN")?;
        let sessions = spans(
            cn,
            kind.eq("MORNING")?,
            kind.eq("AFTERNOON")?,
            !cn && mode.eq("all")?,
            !cn && mode.eq("extended")?,
        );
        let slice = built.call_method1("slice", (py.None(), -1))?;
        let width = built
            .call_method1("int", (period.get_item(slice)?,))?
            .mul(60)?;
        for (opening, closing) in sessions {
            let stamp = |minute: i64| -> PyResult<Bound<'py, PyAny>> {
                let offset = date.call_method1("timedelta", (0, minute * 60))?;
                built.call_method1("int", (start.add(offset)?.call_method0("timestamp")?,))
            };
            let start = stamp(opening)?;
            let stop = stamp(closing)?;
            for t in built
                .call_method1("range", (start, &stop, &width))?
                .try_iter()?
            {
                let t = t?;
                if label.eq("end")? {
                    let end = t.add(&width)?;
                    times.append(if end.gt(&stop)? { &stop } else { &end })?;
                } else {
                    times.append(t)?
                }
            }
        }
        if times.len() >= 2400 {
            break;
        }
    }
    Ok(times)
}
