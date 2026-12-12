//! Trading journal sessions and completed reference candles for plan tracking.
use crate::calendar::{market_zone, Period};
use chrono::{Datelike, NaiveDate, TimeZone};
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyList, PySet, PyString, PyTuple},
};
use std::collections::{HashMap, HashSet};

fn market(name: &str) -> Option<bool> {
    match name {
        "US" => Some(true),
        "CN" => Some(false),
        _ => None,
    }
}

// Other ISO forms accepted by Python keep their original lexicographic grouping.
// For distant dates the platform's installed IANA rules remain authoritative.
pub(super) fn day(s: &str) -> Option<NaiveDate> {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return None;
    }
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    (1970..=2037).contains(&d.year()).then_some(d)
}

fn plan_period(name: &str) -> Option<Period> {
    let period = Period::parse(name)?;
    if let Period::Minutes(n) = period {
        if format!("{n}m") != name {
            return None;
        }
    }
    Some(period)
}

fn session_times(us: bool, kind: &str) -> ((u32, u32), (u32, u32)) {
    let open = if kind == "AFTERNOON" {
        (13, 0)
    } else {
        (9, 30)
    };
    let close = match (us, kind) {
        (true, "MORNING") => (13, 0),
        (true, _) => (16, 0),
        (false, "MORNING") => (11, 30),
        (false, _) => (15, 0),
    };
    (open, close)
}
fn hours(us: bool, day: NaiveDate, kind: &str) -> Option<(i64, i64)> {
    let (open, close) = session_times(us, kind);
    let timestamp = |(h, m)| {
        Some(
            market_zone(us)
                .from_local_datetime(&day.and_hms_opt(h, m, 0)?)
                .single()?
                .timestamp(),
        )
    };
    Some((timestamp(open)?, timestamp(close)?))
}

pub(super) fn canonical_session(name: &str, date: &str, kind: &str) -> Option<(f64, f64)> {
    let (a, b) = hours(market(name)?, day(date)?, kind)?;
    Some((a as f64, b as f64))
}

fn bucket(p: &Period, day: NaiveDate) -> (i32, u32) {
    match p {
        Period::Week => (day.iso_week().year(), day.iso_week().week()),
        Period::Month => (day.year(), day.month()),
        _ => (day.year(), day.ordinal()),
    }
}

fn string(value: &Bound<'_, PyAny>) -> Option<String> {
    value.downcast_exact::<PyString>().ok()?.extract().ok()
}

/// For alternate ISO spellings and dates outside the bundled transition table,
/// use the runtime's date parser and installed IANA zone data.
#[pyfunction]
pub fn plan_session(py: Python<'_>, name: &str, date: &str, kind: &str) -> PyResult<(f64, f64)> {
    if let Some(bounds) = canonical_session(name, date, kind) {
        return Ok(bounds);
    }
    let zone = py
        .import("app.plan_daily")?
        .getattr("ZONES")?
        .get_item(name)?;
    let dt = py.import("datetime")?;
    let day = dt.getattr("date")?.call_method1("fromisoformat", (date,))?;
    let stamp = |(h, m): (u32, u32)| -> PyResult<f64> {
        let time = dt.call_method1("time", (h, m))?;
        dt.getattr("datetime")?
            .call_method1("combine", (&day, time, &zone))?
            .call_method0("timestamp")?
            .extract()
    };
    let (a, b) = session_times(name == "US", kind);
    Ok((stamp(a)?, stamp(b)?))
}

// Preserve original labels for comparison (e.g. compact dates from older
// imports). ISO year is significant for a week spanning New Year's Day.
fn group(py: Python<'_>, period: &str, value: &str) -> PyResult<String> {
    match period {
        "1w" => {
            let (year, week) = if let Some(d) = day(value) {
                let w = d.iso_week();
                (w.year(), w.week())
            } else {
                let parts = py
                    .import("datetime")?
                    .getattr("date")?
                    .call_method1("fromisoformat", (value,))?
                    .call_method0("isocalendar")?;
                (parts.get_item(0)?.extract()?, parts.get_item(1)?.extract()?)
            };
            Ok(format!("{year}-W{week}"))
        }
        "1mo" => Ok(value.chars().take(7).collect()),
        _ => Ok(value.to_owned()),
    }
}

fn daily_period(market: &str, period: &str) -> bool {
    period == "1d" || market == "CN" && period == "240m"
}

fn span(py: Python<'_>, period: &str) -> PyResult<i64> {
    let digits = period
        .char_indices()
        .next_back()
        .map(|(i, _)| &period[..i])
        .unwrap_or("");
    let minutes = match digits.parse::<i64>() {
        Ok(n) => n,
        Err(_) => py
            .import("builtins")?
            .call_method1("int", (digits,))?
            .extract()?,
    };
    minutes
        .checked_mul(60)
        .ok_or_else(|| pyo3::exceptions::PyOverflowError::new_err("period too large"))
}

type Slot = (i64, i64, String);

#[pyfunction]
pub fn plan_slots(name: &str, period: &str, calendar: &Bound<'_, PyAny>) -> PyResult<Vec<Slot>> {
    let py = calendar.py();
    let sorted = py
        .import("builtins")?
        .call_method1("sorted", (calendar.call_method0("items")?,))?;
    let mut groups = HashMap::<String, usize>::new();
    let mut slots: Vec<Slot> = Vec::new();
    for pair in sorted.try_iter()? {
        let pair = pair?;
        let kind = pair.get_item(1)?;
        if !kind.eq("WHOLE")? && !kind.eq("MORNING")? && !kind.eq("AFTERNOON")? {
            continue;
        }
        let label: String = pair.get_item(0)?.extract()?;
        let kind: String = kind.extract()?;
        let (start, end) = plan_session(py, name, &label, &kind)?;
        let (start, end) = (start as i64, end as i64);
        if matches!(period, "1w" | "1mo") {
            let key = group(py, period, &label)?;
            if let Some(&index) = groups.get(&key) {
                slots[index].1 = end;
                slots[index].2 = label;
            } else {
                groups.insert(key, slots.len());
                slots.push((start, end, label));
            }
        } else if daily_period(name, period) {
            slots.push((start, end, label));
        } else {
            let width = span(py, period)?;
            if width == 0 {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "range() arg 3 must not be zero",
                ));
            }
            if width < 0 {
                continue;
            }
            let mut add = |mut t: i64, close: i64| {
                while t < close {
                    let next = t.saturating_add(width).min(close);
                    slots.push((t, next, label.clone()));
                    t = next;
                }
            };
            if name == "CN" && kind == "WHOLE" {
                add(start, start + 7200);
                add(end - 7200, end);
            } else {
                add(start, end);
            }
        }
    }
    Ok(slots)
}

fn bar_day(bar: &Bound<'_, PyDict>) -> Option<NaiveDate> {
    day(&string(&bar.get_item("trade_date").ok()??)?)
}

/// Weekly and monthly completion requires the *entire* supplied calendar,
/// including future sessions. Return the original row objects in input order.
#[pyfunction]
pub fn plan_reference<'py>(
    rows: &Bound<'py, PyAny>,
    period: &str,
    name: &str,
    days: &Bound<'py, PyAny>,
    date: &str,
    cutoff: f64,
) -> PyResult<Bound<'py, PyList>> {
    let py = rows.py();
    let grouped = matches!(period, "1w" | "1mo");
    let mut ends = HashMap::<String, String>::new();
    if grouped {
        for key in days.try_iter()? {
            let d: String = key?.extract()?;
            let k = group(py, period, &d)?;
            let last = ends.entry(k).or_default();
            if d > *last {
                *last = d;
            }
        }
    }
    let minutes = if grouped || daily_period(name, period) {
        None
    } else {
        Some(span(py, period)?)
    };
    let selected = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        let keep = if let Some(width) = minutes {
            let t = row.get_item("time")?;
            t.lt(cutoff)?
                && (row
                    .call_method1("get", ("mode", "regular"))?
                    .eq("regular")?
                    || t.add(width)?.le(cutoff)?)
        } else {
            let d: String = row.get_item("trade_date")?.extract()?;
            if grouped {
                ends.get(&group(py, period, &d)?).unwrap_or(&d).as_str() <= date
            } else {
                d.as_str() <= date
            }
        };
        if keep {
            selected.append(row)?;
        }
    }
    if selected.is_empty() {
        return Ok(selected);
    }
    let last = selected.get_item(selected.len() - 1)?;
    let d: String = last.get_item("trade_date")?.extract()?;
    let complete = if grouped {
        let expected = ends
            .iter()
            .filter(|(_, end)| end.as_str() <= date)
            .max_by_key(|(_, end)| *end);
        let actual = group(py, period, &d)?;
        expected.is_some_and(|(key, _)| *key == actual)
    } else if let Some(width) = minutes {
        d == date && !last.get_item("time")?.add(width)?.lt(cutoff)?
    } else {
        d == date
    };
    Ok(if complete {
        selected
    } else {
        PyList::empty(py)
    })
}

fn exact_time(value: &Bound<'_, PyAny>) -> Option<i64> {
    value.downcast_exact::<PyInt>().ok()?.extract().ok()
}

fn label(p: &Period, us: bool, date: NaiveDate, stamp: i64) -> i64 {
    match p {
        Period::Minutes(n) if us || *n != 240 => stamp,
        _ => {
            let (year, unit) = bucket(p, date);
            i64::from(year) * 1000 + i64::from(unit)
        }
    }
}

type IndexedBars<'py> = (Vec<i64>, Bound<'py, PyList>, Bound<'py, PyDict>, Vec<i64>);

fn integer_series<'py>(
    name: &str,
    period: &str,
    grid: &Bound<'py, PyList>,
    rows: &Bound<'py, PyList>,
    mode: &str,
) -> PyResult<Option<IndexedBars<'py>>> {
    let (Some(us), Some(p)) = (market(name), plan_period(period)) else {
        return Ok(None);
    };
    let mut ends = Vec::with_capacity(grid.len());
    let mut grid_closes = HashMap::new();
    let mut first_day = None;
    for slot in grid.iter() {
        let Ok(slot) = slot.downcast_exact::<PyTuple>() else {
            return Ok(None);
        };
        if slot.len() != 3 {
            return Ok(None);
        }
        let (Some(a), Some(b), Some(d)) = (
            exact_time(&slot.get_item(0)?),
            exact_time(&slot.get_item(1)?),
            string(&slot.get_item(2)?).and_then(|s| day(&s)),
        ) else {
            return Ok(None);
        };
        ends.push(b);
        grid_closes.insert(label(&p, us, d, a), b);
        first_day.get_or_insert(d);
    }
    let grid_ends: HashSet<_> = ends.iter().copied().collect();
    let mut sorted = Vec::with_capacity(rows.len());
    for r in rows.iter() {
        let Ok(row) = r.downcast_into_exact::<PyDict>() else {
            return Ok(None);
        };
        let Some(t) = row.get_item("time")?.as_ref().and_then(exact_time) else {
            return Ok(None);
        };
        let Some(date) = bar_day(&row) else {
            return Ok(None);
        };
        sorted.push((t, date, row));
    }
    sorted.sort_by_key(|r| r.0);
    let minutes = match p {
        Period::Minutes(n) => Some(n * 60),
        _ => None,
    };
    let mut timestamps = Vec::new();
    let bars = PyList::empty(rows.py());
    let by_end = PyDict::new(rows.py());
    for (t, date, row) in sorted {
        let end_label = minutes.is_some()
            && (us || period != "240m")
            && row
                .get_item("bar_label")?
                .map(|v| v.eq("end"))
                .transpose()?
                .unwrap_or(false);
        let matched = if end_label {
            grid_ends.get(&t)
        } else {
            grid_closes.get(&label(&p, us, date, t))
        };
        let close = if let Some(&v) = matched {
            by_end.set_item(v, &row)?;
            v
        } else if let Some(first) = first_day {
            if date < first {
                t
            } else if let Some(span) = minutes.filter(|_| mode != "regular") {
                let session = row.get_item("session")?;
                let is_session = |name| {
                    session
                        .as_ref()
                        .map(|v| v.eq(name))
                        .transpose()
                        .map(|x| x.unwrap_or(false))
                };
                if is_session("regular")? || (mode == "extended" && is_session("overnight")?) {
                    continue;
                }
                if end_label {
                    t
                } else if let Some(end) = t.checked_add(span) {
                    end
                } else {
                    return Ok(None);
                }
            } else {
                continue;
            }
        } else {
            return Ok(None);
        };
        timestamps.push(close);
        bars.append(row)?;
    }
    Ok(Some((timestamps, bars, by_end, ends)))
}

// Older journals can contain fractional or unbounded timestamps and compact
// dates. Keep those keys as objects so distinct closes never round together.
type Series<'py> = (
    Bound<'py, PyList>,
    Bound<'py, PyList>,
    Bound<'py, PyDict>,
    Bound<'py, PyList>,
);
#[pyfunction]
pub fn plan_series<'py>(
    name: &str,
    period: &str,
    grid: &Bound<'py, PyAny>,
    rows: &Bound<'py, PyAny>,
    mode: &str,
) -> PyResult<Series<'py>> {
    let py = grid.py();
    if let (Ok(g), Ok(rs)) = (
        grid.downcast_exact::<PyList>(),
        rows.downcast_exact::<PyList>(),
    ) {
        if let Some((times, bars, index, closes)) = integer_series(name, period, g, rs, mode)? {
            return Ok((
                PyList::new(py, times)?,
                bars,
                index,
                PyList::new(py, closes)?,
            ));
        }
    }
    let key = |date: Bound<'py, PyAny>, stamp: Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
        if matches!(period, "1w" | "1mo") {
            Ok(group(py, period, &date.extract::<String>()?)?
                .into_pyobject(py)?
                .into_any())
        } else if daily_period(name, period) {
            Ok(date)
        } else {
            Ok(stamp)
        }
    };
    let grid_ends = PyList::empty(py);
    let closes = PyDict::new(py);
    let close_set = PySet::empty(py)?;
    for slot in grid.try_iter()? {
        let slot = slot?;
        let end = slot.get_item(1)?;
        close_set.add(&end)?;
        grid_ends.append(&end)?;
        closes.set_item(key(slot.get_item(2)?, slot.get_item(0)?)?, end)?;
    }
    let times = PyList::empty(py);
    let bars = PyList::empty(py);
    let by_end = PyDict::new(py);
    let opts = PyDict::new(py);
    opts.set_item(
        "key",
        py.import("operator")?
            .call_method1("itemgetter", ("time",))?,
    )?;
    let sorted = py
        .import("builtins")?
        .getattr("sorted")?
        .call((rows,), Some(&opts))?;
    for row in sorted.try_iter()? {
        let row = row?;
        let t = row.get_item("time")?;
        let date = row.get_item("trade_date")?;
        let lookup = key(date.clone(), t.clone())?;
        let minute = period.ends_with('m');
        let end_label = minute
            && !daily_period(name, period)
            && row.call_method1("get", ("bar_label",))?.eq("end")?;
        let matched = if end_label {
            close_set.contains(&t)?.then(|| t.clone())
        } else {
            closes.get_item(lookup)?
        };
        let end = if let Some(end) = matched {
            by_end.set_item(&end, &row)?;
            end
        } else if date.lt(grid.get_item(0)?.get_item(2)?)? {
            t
        } else if minute && mode != "regular" {
            let session = row.call_method1("get", ("session",))?;
            if session.eq("regular")? || (mode == "extended" && session.eq("overnight")?) {
                continue;
            }
            if end_label {
                t
            } else {
                t.add(span(py, period)?)?
            }
        } else {
            continue;
        };
        times.append(end)?;
        bars.append(row)?;
    }
    Ok((times, bars, by_end, grid_ends))
}
