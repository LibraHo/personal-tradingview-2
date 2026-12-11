//! Trading journal sessions and completed reference candles for plan tracking.
use crate::calendar::{market_zone, Period};
use chrono::{Datelike, NaiveDate, TimeZone};
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString, PyTuple},
};
use std::collections::{BTreeMap, HashMap, HashSet};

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

fn hours(us: bool, day: NaiveDate, kind: &str) -> Option<(i64, i64)> {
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

#[pyfunction]
pub fn plan_session(name: &str, date: &str, kind: &str) -> Option<(f64, f64)> {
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

type Slot = (i64, i64, String);

#[pyfunction]
pub fn plan_slots(name: &str, period: &str, calendar: &Bound<'_, PyDict>) -> Option<Vec<Slot>> {
    let us = market(name)?;
    let period = plan_period(period)?;
    let mut days = BTreeMap::new();
    for (date, kind) in calendar.iter() {
        let kind = string(&kind)?;
        if matches!(kind.as_str(), "WHOLE" | "MORNING" | "AFTERNOON") {
            let label = string(&date)?;
            days.insert(day(&label)?, (label, kind));
        } else {
            // The caller sorts the entire mapping before filtering holidays.
            string(&date)?;
        }
    }
    let mut groups = BTreeMap::new();
    let mut slots = Vec::new();
    for (date, (label, kind)) in days {
        let (start, end) = hours(us, date, &kind)?;
        match period {
            Period::Week | Period::Month => {
                let key = bucket(&period, date);
                let first = groups.get(&key).map_or(start, |s: &Slot| s.0);
                groups.insert(key, (first, end, label));
            }
            Period::Minutes(n) if us || n != 240 => {
                let mut add = |mut t: i64, close: i64| {
                    while t < close {
                        let next = (t + n * 60).min(close);
                        slots.push((t, next, label.clone()));
                        t = next;
                    }
                };
                if !us && kind == "WHOLE" {
                    add(start, start + 7200);
                    add(end - 7200, end);
                } else {
                    add(start, end);
                }
            }
            _ => slots.push((start, end, label)),
        }
    }
    if !groups.is_empty() {
        slots.extend(groups.into_values());
    }
    Some(slots)
}

fn bar_day(bar: &Bound<'_, PyDict>) -> Option<NaiveDate> {
    day(&string(&bar.get_item("trade_date").ok()??)?)
}

#[pyfunction]
pub fn plan_reference<'py>(
    rows: &Bound<'py, PyList>,
    period: &str,
    name: &str,
    days: &Bound<'py, PyDict>,
    date: &str,
    cutoff: f64,
) -> PyResult<Option<Bound<'py, PyList>>> {
    let (Some(us), Some(p), Some(as_of)) = (market(name), plan_period(period), day(date)) else {
        return Ok(None);
    };
    let mut ends = BTreeMap::new();
    let grouped = matches!(p, Period::Week | Period::Month);
    if grouped {
        for (k, _) in days.iter() {
            let Some(d) = string(&k).and_then(|s| day(&s)) else {
                return Ok(None);
            };
            let last = ends.entry(bucket(&p, d)).or_insert(d);
            *last = (*last).max(d);
        }
    }
    let minutes = match p {
        Period::Minutes(n) if us || n != 240 => Some(n * 60),
        _ => None,
    };
    let selected = PyList::empty(rows.py());
    let mut last_day = None;
    for row in rows.iter() {
        let Ok(bar) = row.downcast_exact::<PyDict>() else {
            return Ok(None);
        };
        let Some(d) = bar_day(bar) else {
            return Ok(None);
        };
        let keep = if let Some(span) = minutes {
            let stamp = row.get_item("time")?;
            stamp.lt(cutoff)?
                && (match bar.get_item("mode")? {
                    None => true,
                    Some(v) => v.eq("regular")?,
                } || stamp.add(span)?.le(cutoff)?)
        } else {
            ends.get(&bucket(&p, d)).copied().unwrap_or(d) <= as_of
        };
        if keep {
            selected.append(row)?;
            last_day = Some(d);
        }
    }
    let complete = match (last_day, minutes) {
        (None, _) => false,
        (Some(d), Some(span)) => {
            d == as_of
                && !selected
                    .as_any()
                    .get_item(-1)?
                    .get_item("time")?
                    .add(span)?
                    .lt(cutoff)?
        }
        (Some(d), None) if grouped => ends
            .values()
            .filter(|last| **last <= as_of)
            .max()
            .is_some_and(|last| bucket(&p, *last) == bucket(&p, d)),
        (Some(d), None) => d == as_of,
    };
    Ok(Some(if complete {
        selected
    } else {
        PyList::empty(rows.py())
    }))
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

#[pyfunction]
pub fn plan_series<'py>(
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
