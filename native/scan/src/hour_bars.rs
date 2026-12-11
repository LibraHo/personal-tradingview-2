//! Rebuild OpenD's session-aligned two/four-hour candles from hourly history or pushes.
use chrono::{Datelike, TimeZone, Timelike};
use chrono_tz::America::New_York;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyInt, PyList};
use std::collections::{BTreeMap, HashMap};

fn width(period: &str) -> Option<i64> {
    match period {
        "120m" => Some(7200),
        "240m" => Some(14400),
        _ => None,
    }
}

fn bucket(stamp: i64, width: i64, end_label: bool) -> Option<i64> {
    let stamp = stamp.checked_sub(i64::from(end_label))?;
    let local = New_York.timestamp_opt(stamp, 0).single()?;
    if !(1..=9999).contains(&local.year()) {
        return None;
    }
    let day = local.date_naive();
    let (date, hour, minute) = match local.hour() * 60 + local.minute() {
        0..240 => (day.pred_opt()?, 20, 0),
        240..570 => (day, 4, 0),
        570..960 => (day, 9, 30),
        960..1200 => (day, 16, 0),
        _ => (day, 20, 0),
    };
    let anchor = New_York
        .from_local_datetime(&date.and_hms_opt(hour, minute, 0)?)
        .single()?
        .timestamp();
    Some(anchor + (stamp - anchor).div_euclid(width) * width)
}

#[pyfunction]
pub fn hour_bucket(stamp: i64, period: &str, end_label: bool) -> Option<i64> {
    bucket(stamp, width(period)?, end_label)
}

#[pyfunction]
pub fn aggregate_hours<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyList>,
    period: &str,
    end_label: bool,
) -> PyResult<Option<Vec<Bound<'py, PyDict>>>> {
    let Some(width) = width(period) else {
        return Ok(None);
    };
    let mut source = BTreeMap::new();
    for row in bars.iter() {
        let Ok(bar) = row.downcast_into_exact::<PyDict>() else {
            return Ok(None);
        };
        let time = bar.as_any().get_item("time")?;
        let Some(stamp) = time
            .downcast_exact::<PyInt>()
            .ok()
            .and_then(|v| v.extract::<i64>().ok())
        else {
            return Ok(None);
        };
        let Some(start) = bucket(stamp, width, end_label) else {
            return Ok(None);
        };
        source.insert(stamp, (start, bar));
    }
    let mut slots: HashMap<i64, usize> = HashMap::new();
    let mut output: Vec<Bound<'py, PyDict>> = Vec::new();
    for (start, bar) in source.into_values() {
        if let Some(&slot) = slots.get(&start) {
            let item = &output[slot];
            for key in ["high", "low"] {
                let prior = item.as_any().get_item(key)?;
                let next = bar.as_any().get_item(key)?;
                if (key == "high" && next.gt(&prior)?) || (key == "low" && next.lt(&prior)?) {
                    item.set_item(key, next)?;
                }
            }
            item.set_item("close", bar.as_any().get_item("close")?)?;
            for key in ["volume", "turnover"] {
                let prior = item.as_any().get_item(key)?;
                let next = bar.as_any().get_item(key)?;
                if prior.is_none() || next.is_none() {
                    item.set_item(key, py.None())?;
                } else {
                    // Preserve exact integer volume, including totals above 2^53.
                    item.set_item(key, prior.add(next)?)?;
                }
            }
        } else {
            let item = PyDict::new(py);
            for key in ["open", "high", "low", "close", "volume", "turnover"] {
                item.set_item(key, bar.as_any().get_item(key)?)?;
            }
            item.set_item("time", start)?;
            slots.insert(start, output.len());
            output.push(item);
        }
    }
    Ok(Some(output))
}

/// Python datetime retains the legacy coercion and error behavior for fractional timestamps,
/// old timezone rules and nonstandard period widths. Ordinary broker hours use chrono directly.
#[pyfunction]
pub fn market_hour_bucket<'py>(
    py: Python<'py>,
    stamp: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let end = label.as_any().eq("end")?;
    if let (Ok(n), Ok(p)) = (
        stamp.downcast_exact::<PyInt>(),
        period.downcast_exact::<pyo3::types::PyString>(),
    ) {
        if let Some(value) = n
            .extract::<i64>()
            .ok()
            .and_then(|t| width(&p.extract::<String>().ok()?).and_then(|w| bucket(t, w, end)))
        {
            return Ok(value.into_pyobject(py)?.into_any());
        }
    }
    let value = if end {
        py.import("operator")?.call_method1("isub", (stamp, 1))?
    } else {
        stamp.clone()
    };
    let dates = py.import("datetime")?;
    let zone = py
        .import("zoneinfo")?
        .call_method1("ZoneInfo", ("America/New_York",))?;
    let dt = dates
        .getattr("datetime")?
        .call_method1("fromtimestamp", (&value, zone))?;
    let minutes =
        dt.getattr("hour")?.extract::<i32>()? * 60 + dt.getattr("minute")?.extract::<i32>()?;
    let options = PyDict::new(py);
    for key in ["hour", "minute", "second", "microsecond"] {
        options.set_item(key, 0)?
    }
    let mut anchor = dt.call_method("replace", (), Some(&options))?;
    if minutes < 240 {
        anchor = anchor.sub(dates.call_method1("timedelta", (1,))?)?;
    }
    let (h, m) = match minutes {
        0..240 => (20, 0),
        240..570 => (4, 0),
        570..960 => (9, 30),
        960..1200 => (16, 0),
        _ => (20, 0),
    };
    let hm = PyDict::new(py);
    hm.set_item("hour", h)?;
    hm.set_item("minute", m)?;
    anchor = anchor.call_method("replace", (), Some(&hm))?;
    let builtins = py.import("builtins")?;
    let slice = builtins.call_method1("slice", (py.None(), -1))?;
    let width = builtins
        .call_method1("int", (period.get_item(slice)?,))?
        .mul(60)?;
    let start = builtins.call_method1("int", (anchor.call_method0("timestamp")?,))?;
    let delta = builtins.call_method1("int", (value,))?.sub(&start)?;
    start.add(delta.floor_div(&width)?.mul(width)?)
}

#[pyfunction]
pub fn market_hour_bars<'py>(
    py: Python<'py>,
    bars: &Bound<'py, PyAny>,
    period: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    if let (Ok(rows), Ok(period), Ok(label)) = (
        bars.downcast_exact::<PyList>(),
        period.downcast_exact::<pyo3::types::PyString>(),
        label.downcast_exact::<pyo3::types::PyString>(),
    ) {
        if let Some(fast) = aggregate_hours(
            py,
            rows,
            &period.extract::<String>()?,
            label.as_any().eq("end")?,
        )? {
            return PyList::new(py, fast);
        }
    }
    // Dict insertion retains the first time key object even when a corrected bar compares equal.
    let unique = PyDict::new(py);
    for bar in bars.try_iter()? {
        let bar = bar?;
        unique.set_item(bar.get_item("time")?, bar)?
    }
    let sorted = py
        .import("builtins")?
        .call_method1("sorted", (unique.items(),))?;
    let series = PyDict::new(py);
    for pair in sorted.try_iter()? {
        let pair = pair?;
        let stamp = market_hour_bucket(py, &pair.get_item(0)?, period, label)?;
        let bar = pair.get_item(1)?;
        if let Some(item) = series.get_item(&stamp)? {
            let hi = item.get_item("high")?;
            let h = bar.get_item("high")?;
            let high = if h.gt(&hi)? { h } else { hi };
            let lo = item.get_item("low")?;
            let l = bar.get_item("low")?;
            let low = if l.lt(&lo)? { l } else { lo };
            let close = bar.get_item("close")?;
            item.set_item("high", high)?;
            item.set_item("low", low)?;
            item.set_item("close", close)?;
            for key in ["volume", "turnover"] {
                let a = item.get_item(key)?;
                let b = bar.get_item(key)?;
                if a.is_none() || b.is_none() {
                    item.set_item(key, py.None())?
                } else {
                    item.set_item(key, a.add(b)?)?
                }
            }
        } else {
            let item = PyDict::new(py);
            for key in ["open", "high", "low", "close", "volume", "turnover"] {
                item.set_item(key, bar.get_item(key)?)?
            }
            item.set_item("time", &stamp)?;
            series.set_item(stamp, item)?;
        }
    }
    Ok(series.values())
}
