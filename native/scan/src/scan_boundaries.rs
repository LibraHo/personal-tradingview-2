//! Latest required close and next cache expiry on the exchange's trading calendar.
use crate::calendar::{canonical_day, market_zone};
use crate::monitor_clock::{local, segments, stamp};
use chrono::{Datelike, NaiveDate};
use chrono_tz::Tz;
use pyo3::{
    exceptions::{PyOverflowError, PyZeroDivisionError},
    prelude::*,
    types::{PyDict, PyInt, PyList},
    IntoPyObjectExt,
};
use std::collections::HashSet;

fn date_value(obj: &Bound<'_, PyAny>) -> PyResult<NaiveDate> {
    NaiveDate::from_ymd_opt(
        obj.getattr("year")?.extract()?,
        obj.getattr("month")?.extract()?,
        obj.getattr("day")?.extract()?,
    )
    .ok_or_else(range_error)
}

fn range_error() -> PyErr {
    PyOverflowError::new_err("date value out of range")
}

fn epoch(day: NaiveDate, minute: i64, zone: Tz) -> PyResult<f64> {
    if day.year() == 1 && day.ordinal() == 1 && minute < 0 {
        return Err(range_error());
    }
    Ok(stamp(day, minute, zone).ok_or_else(range_error)? as f64)
}

fn width(py: Python<'_>, period: &str) -> PyResult<f64> {
    let Some(part) = period.strip_suffix('m') else {
        return Ok(0.);
    };
    if let Ok(n) = part.parse::<i32>() {
        return Ok(f64::from(n) * 60.);
    }
    let n = py.get_type::<PyInt>().call1((part,))?;
    n.mul(60)?.extract()
}

fn include(mode: &str, kind: &str) -> bool {
    kind == "regular" || (mode != "regular" && (kind != "all" || mode == "all"))
}

fn sorted<'py>(py: Python<'py>, days: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyList>> {
    Ok(py
        .import("builtins")?
        .call_method1("sorted", (days,))?
        .downcast_into()?)
}

fn required_close(
    py: Python<'_>,
    days: &Bound<'_, PyAny>,
    keys: &Bound<'_, PyList>,
    us: bool,
    period: &str,
    mode: &str,
    now: f64,
) -> PyResult<Option<f64>> {
    let zone = market_zone(us);
    let intraday = period.ends_with('m') && (us || period != "240m");
    let width = if intraday { width(py, period)? } else { 0. };
    let mut seen = HashSet::new();
    for index in (0..keys.len()).rev() {
        let key = keys.get_item(index)?;
        let day = match key
            .extract::<String>()
            .ok()
            .and_then(|s| canonical_day(&s).filter(|d| d.year() != 0))
        {
            Some(date) => date,
            None => date_value(
                &py.import("datetime")?
                    .getattr("date")?
                    .call_method1("fromisoformat", (&key,))?,
            )?,
        };
        let kind = days.get_item(&key)?;
        let spans = segments(us, &kind.extract::<String>().unwrap_or_default());
        if spans.is_empty() {
            continue;
        }
        if !intraday {
            let bucket = match period {
                "1w" => {
                    let iso = day.iso_week();
                    (iso.year(), iso.week())
                }
                "1mo" => (day.year(), day.month()),
                _ => (day.year(), day.ordinal()),
            };
            if !seen.insert(bucket) {
                continue;
            }
        }
        for (a, b, _) in spans.into_iter().rev().filter(|s| include(mode, s.2)) {
            let start = epoch(day, a, zone)?;
            let end = epoch(day, b, zone)?;
            if end <= now {
                return Ok(Some(end));
            }
            if intraday && start + width <= now {
                if width == 0.0 {
                    return Err(PyZeroDivisionError::new_err("float floor division by zero"));
                }
                return Ok(Some(start + ((now - start) / width).floor() * width));
            }
            if !intraday {
                break;
            }
        }
    }
    Ok(None)
}

fn py_zone<'py>(py: Python<'py>, zone: Tz) -> PyResult<Bound<'py, PyAny>> {
    py.import("zoneinfo")?
        .getattr("ZoneInfo")?
        .call1((zone.name(),))
}

fn next<'py>(
    py: Python<'py>,
    days: &Bound<'py, PyAny>,
    keys: &Bound<'py, PyList>,
    us: bool,
    period: &str,
    mode: &str,
    now: f64,
    live: bool,
) -> PyResult<Py<PyAny>> {
    let zone = market_zone(us);
    let today = match local(now, zone) {
        Some(date) => date.date_naive(),
        None => date_value(
            &py.import("datetime")?
                .getattr("datetime")?
                .call_method1("fromtimestamp", (now, py_zone(py, zone)?))?,
        )?,
    };
    let first = today
        .pred_opt()
        .filter(|d| d.year() > 0)
        .ok_or_else(range_error)?
        .to_string();
    let width = width(py, period)?;
    let first_index = py
        .import("bisect")?
        .call_method1("bisect_left", (keys, first))?
        .extract::<usize>()?;
    let next_minute = ((now / 60.).floor() as i64) * 60 + 60;
    for index in first_index..keys.len() {
        let key = keys.get_item(index)?;
        let day = key
            .extract::<String>()
            .ok()
            .and_then(|s| canonical_day(&s).filter(|d| d.year() != 0));
        let midnight = if day.is_none() {
            let args = PyDict::new(py);
            args.set_item("tzinfo", py_zone(py, zone)?)?;
            Some(
                py.import("datetime")?
                    .getattr("datetime")?
                    .call_method1("fromisoformat", (&key,))?
                    .call_method("replace", (), Some(&args))?,
            )
        } else {
            None
        };
        let clock = |minute: i64| -> PyResult<f64> {
            if let Some(day) = day {
                return epoch(day, minute, zone);
            }
            let delta = py
                .import("datetime")?
                .getattr("timedelta")?
                .call1((0, minute * 60))?;
            midnight
                .as_ref()
                .unwrap()
                .add(delta)?
                .call_method0("timestamp")?
                .extract()
        };
        let kind = days.get_item(&key)?;
        for (a, b, _) in segments(us, &kind.extract::<String>().unwrap_or_default())
            .into_iter()
            .filter(|s| include(mode, s.2))
        {
            let start = clock(a)?;
            let end = clock(b)?;
            if end <= now {
                continue;
            }
            if live && now < start {
                return start.into_py_any(py);
            }
            if live && (next_minute as f64) < end {
                return next_minute.into_py_any(py);
            }
            if !live && width != 0. {
                return end
                    .min(start + (((now - start) / width).floor().max(0.) + 1.) * width)
                    .into_py_any(py);
            }
            return end.into_py_any(py);
        }
    }
    next_minute.into_py_any(py)
}

#[pyfunction]
pub fn scan_due_close(
    py: Python<'_>,
    days: &Bound<'_, PyAny>,
    symbol: &str,
    period: &str,
    mode: &str,
    now: f64,
) -> PyResult<Option<f64>> {
    required_close(
        py,
        days,
        &sorted(py, days)?,
        symbol.starts_with("US."),
        period,
        mode,
        now,
    )
}

#[pyfunction]
pub fn scan_next_change(
    py: Python<'_>,
    days: &Bound<'_, PyAny>,
    symbol: &str,
    period: &str,
    mode: &str,
    now: f64,
    live: bool,
) -> PyResult<Py<PyAny>> {
    next(
        py,
        days,
        &sorted(py, days)?,
        symbol.starts_with("US."),
        period,
        mode,
        now,
        live,
    )
}

#[pyfunction]
pub fn scan_history_limits(
    py: Python<'_>,
    days: &Bound<'_, PyAny>,
    symbol: &str,
    period: &str,
    source_period: &str,
    mode: &str,
    now: f64,
    live: bool,
) -> PyResult<(Py<PyAny>, Option<f64>, Option<f64>)> {
    let keys = sorted(py, days)?;
    let us = symbol.starts_with("US.");
    let expires = next(py, days, &keys, us, source_period, mode, now, live)?;
    let closed = required_close(py, days, &keys, us, period, mode, now)?;
    let native = if source_period == period {
        closed
    } else {
        required_close(py, days, &keys, us, source_period, mode, now)?
    };
    Ok((expires, closed, native))
}
