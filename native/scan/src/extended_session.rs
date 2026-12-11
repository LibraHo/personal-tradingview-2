//! Build US session grids, annotate extended-hours samples, and select monitor observations.
use crate::monitor_clock::{local, segments, stamp};
use chrono::{NaiveDate, Timelike};
use chrono_tz::America::New_York;
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyList, PyString},
};
use std::collections::{HashMap, HashSet};

#[pyfunction]
pub fn us_segments<'py>(
    py: Python<'py>,
    days: &Bound<'py, PyDict>,
    mode: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    for (key, kind) in days {
        let canonical = key
            .extract::<String>()
            .ok()
            .filter(|text| {
                text.len() == 10
                    && !text.starts_with("0000")
                    && text.bytes().enumerate().all(|(i, b)| {
                        if i == 4 || i == 7 {
                            b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    })
            })
            .and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok());
        let date = match canonical {
            Some(date) => date,
            _ => {
                let d = py
                    .import("datetime")?
                    .getattr("date")?
                    .call_method1("fromisoformat", (&key,))?;
                NaiveDate::from_ymd_opt(
                    d.getattr("year")?.extract()?,
                    d.getattr("month")?.extract()?,
                    d.getattr("day")?.extract()?,
                )
                .unwrap()
            }
        };
        let bounds = PyList::empty(py);
        for (start, end, category) in
            segments(true, kind.extract::<String>().as_deref().unwrap_or(""))
        {
            if (category == "all" && mode != "all") || (mode == "regular" && category != "regular")
            {
                continue;
            }
            let name = match category {
                "all" => "overnight",
                "regular" => "regular",
                _ if start == 240 => "pre",
                _ => "post",
            };
            let wall = |minutes| {
                if minutes < 0 && date == NaiveDate::from_ymd_opt(1, 1, 1).unwrap() {
                    return Err(pyo3::exceptions::PyOverflowError::new_err(
                        "date value out of range",
                    ));
                }
                stamp(date, minutes, New_York).ok_or_else(|| {
                    pyo3::exceptions::PyOverflowError::new_err("date value out of range")
                })
            };
            bounds.append((wall(start)? as f64, wall(end)? as f64, name))?;
        }
        out.set_item(key, bounds)?;
    }
    Ok(out)
}

fn width(py: Python<'_>, period: &str) -> PyResult<i64> {
    // Only the trailing period designator is stripped, as for the original grid.
    let prefix = period
        .char_indices()
        .next_back()
        .map_or("", |(i, _)| &period[..i]);
    let n = py.get_type::<PyInt>().call1((prefix,))?.mul(60)?;
    n.extract()
}

fn lesser<'py>(a: Bound<'py, PyAny>, b: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    Ok(if b.lt(&a)? { b.clone() } else { a })
}

fn exchange_date(py: Python<'_>, instant: &Bound<'_, PyAny>) -> PyResult<(NaiveDate, bool)> {
    let local_time = instant
        .extract::<f64>()
        .ok()
        .and_then(|v| local(v, New_York));
    Ok(if let Some(t) = local_time {
        (t.date_naive(), t.hour() >= 20)
    } else {
        let tz = py
            .import("zoneinfo")?
            .getattr("ZoneInfo")?
            .call1(("America/New_York",))?;
        let t = py
            .import("datetime")?
            .getattr("datetime")?
            .call_method1("fromtimestamp", (&instant, tz))?;
        (
            NaiveDate::from_ymd_opt(
                t.getattr("year")?.extract()?,
                t.getattr("month")?.extract()?,
                t.getattr("day")?.extract()?,
            )
            .unwrap(),
            t.getattr("hour")?.ge(20)?,
        )
    })
}

#[pyfunction]
#[pyo3(signature=(bars,period,segments,now,aggregate=false))]
pub fn extended_bars<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
    period: &str,
    segments: &Bound<'py, PyDict>,
    now: &Bound<'py, PyAny>,
    aggregate: bool,
) -> PyResult<Bound<'py, PyList>> {
    let step = width(py, period)?;
    let output = PyDict::new(py);
    let mut pieces: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut last_dates = None;
    for bar in bars.try_iter()? {
        let bar = bar?;
        for field in ["open", "high", "low", "close"] {
            let v = bar.call_method1("get", (field,))?;
            if !(v.is_instance_of::<PyFloat>() || v.is_instance_of::<PyInt>())
                || !v.extract::<f64>()?.is_finite()
            {
                return Err(PyValueError::new_err("行情包含无效数值"));
            }
        }
        let time = bar.get_item("time")?;
        let end_label = bar.call_method1("get", ("bar_label", "start"))?.eq("end")?;
        let instant = time.sub(u8::from(end_label))?;
        let (date, overnight) = exchange_date(py, &instant)?;
        if !last_dates
            .as_ref()
            .is_some_and(|(d, night, _, _)| *d == date && *night == overnight)
        {
            let trade = if overnight {
                date.succ_opt()
                    .filter(|d| chrono::Datelike::year(d) <= 9999)
                    .ok_or_else(|| {
                        pyo3::exceptions::PyOverflowError::new_err("date value out of range")
                    })?
            } else {
                date
            };
            last_dates = Some((
                date,
                overnight,
                PyString::new(py, &date.to_string()),
                PyString::new(py, &trade.to_string()),
            ));
        }
        let (_, _, calendar_day, trade_day) = last_dates.as_ref().unwrap();
        let Some(spans) = segments.get_item(trade_day)? else {
            continue;
        };
        for span in spans.try_iter()? {
            let span = span?;
            let opening = span.get_item(0)?;
            let closing = span.get_item(1)?;
            if !(opening.le(&instant)? && instant.lt(&closing)?) {
                continue;
            }
            let grid = |step| opening.add(instant.sub(&opening)?.floor_div(step)?.mul(step)?);
            let start = if end_label || aggregate {
                grid(step)?
            } else {
                time.clone()
            };
            let end = if end_label && !aggregate {
                time.clone()
            } else {
                lesser(start.add(step)?, &closing)?
            };
            if start.gt(now)? {
                break;
            }
            let observed = if end_label {
                time.clone()
            } else {
                lesser(time.add(3600)?, &closing)?
            };
            let key = if aggregate {
                let key = py.get_type::<PyInt>().call1((&start,))?;
                let part = py.get_type::<PyInt>().call1((grid(3600)?,))?.extract()?;
                pieces.entry(key.extract()?).or_default().insert(part);
                key
            } else {
                time.clone()
            };
            if let Some(item) = output.get_item(&key)? {
                let high = bar.get_item("high")?;
                if high.gt(item.get_item("high")?)? {
                    item.set_item("high", high)?;
                }
                let low = bar.get_item("low")?;
                if low.lt(item.get_item("low")?)? {
                    item.set_item("low", low)?;
                }
                item.set_item("close", bar.get_item("close")?)?;
                if aggregate && observed.ge(&end)? {
                    item.set_item("confirmed", end.le(now)?)?;
                }
                for field in ["volume", "turnover"] {
                    let left = item.call_method1("get", (field,))?;
                    let right = bar.call_method1("get", (field,))?;
                    item.set_item(
                        field,
                        if left.is_none() || right.is_none() {
                            py.None().into_bound(py)
                        } else {
                            left.add(right)?
                        },
                    )?;
                }
            } else {
                let name = span.get_item(2)?;
                let item = PyDict::new(py);
                item.call_method1("update", (&bar,))?;
                item.set_item("time", &key)?;
                item.set_item("open_time", start)?;
                item.set_item("close_time", &end)?;
                item.set_item(
                    "confirmed",
                    end.le(now)? && (!aggregate || observed.ge(&end)?),
                )?;
                item.set_item("calendar_date", calendar_day)?;
                item.set_item("trade_date", trade_day)?;
                item.set_item("session", &name)?;
                item.set_item("session_date", trade_day.add(":")?.add(name)?)?;
                if aggregate {
                    item.set_item("bar_label", "start")?;
                }
                output.set_item(key, item)?;
            }
            break;
        }
    }
    if !aggregate {
        return Ok(output.values());
    }
    let complete = PyList::empty(py);
    for (key, bar) in output {
        let k: i64 = key.extract()?;
        let close = bar.get_item("close_time")?;
        let through = if close.le(now)? {
            py.get_type::<PyInt>().call1((close,))?.extract::<i64>()?
        } else {
            k + 3600
                * py.get_type::<PyInt>()
                    .call1((now.sub(&key)?.floor_div(3600)?,))?
                    .extract::<i64>()?
                    .max(1)
        };
        if (k..through).step_by(3600).all(|t| pieces[&k].contains(&t)) {
            complete.append(bar)?;
        }
    }
    Ok(complete)
}

#[pyfunction]
pub fn session_values<'py>(
    py: Python<'py>,
    values: &Bound<'py, PyAny>,
    bars: &Bound<'py, PyAny>,
    window: &Bound<'py, PyAny>,
    period: &str,
    now: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let selected = PyList::empty(py);
    let close = window.call_method1("close_for", (period,))?;
    if !close.is_none() {
        for v in values.try_iter()? {
            let v = v?;
            if v.get_item("confirmed")?.is_truthy()? && v.get_item("close_time")?.eq(&close)? {
                selected.append(v)?;
            }
        }
        return Ok(selected);
    }
    if !period.ends_with('m') && !window.getattr("mode")?.eq("regular")? {
        return Ok(selected);
    }
    let candles = PyDict::new(py);
    for b in bars.try_iter()? {
        let b = b?;
        candles.set_item(b.get_item("time")?, b)?;
    }
    for v in values.try_iter()? {
        let v = v?;
        let close = v.get_item("close_time")?;
        let hit = if v.get_item("confirmed")?.is_truthy()? {
            window.getattr("start")?.lt(&close)? && close.le(window.getattr("end")?)?
        } else {
            window.getattr("start")?.le(now)?
                && now.lt(window.getattr("end")?)?
                && candles
                    .as_any()
                    .get_item(v.get_item("time")?)?
                    .get_item("open_time")?
                    .le(now)?
                && now.lt(close)?
        };
        if hit {
            selected.append(v)?;
        }
    }
    Ok(selected)
}

#[pyfunction]
pub fn required_extended_close<'py>(
    py: Python<'py>,
    segments: &Bound<'py, PyDict>,
    now: &Bound<'py, PyAny>,
    period: &str,
    mode: &str,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let step = width(py, period)?;
    let days = segments.values();
    for i in (0..days.len()).rev() {
        for span in days.get_item(i)?.try_iter()? {
            let span = span?;
            let name = span.get_item(2)?;
            let eligible = if mode == "all" {
                name.eq("overnight")?
            } else {
                name.eq("pre")? || name.eq("post")?
            };
            if !eligible {
                continue;
            }
            let opening = span.get_item(0)?;
            let closing = span.get_item(1)?;
            if opening.le(now)? && now.lt(closing.add(60)?)? {
                if now.ge(&closing)? {
                    return Ok(Some(closing));
                }
                let elapsed = lesser(now.sub(120)?, &closing)?.sub(&opening)?;
                return if elapsed.ge(step)? {
                    Ok(Some(opening.add(elapsed.floor_div(step)?.mul(step)?)?))
                } else {
                    Ok(None)
                };
            }
        }
    }
    Ok(None)
}
