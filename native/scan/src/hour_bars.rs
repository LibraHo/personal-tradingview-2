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
        source.insert(stamp, bar);
    }
    let mut slots: HashMap<i64, usize> = HashMap::new();
    let mut output: Vec<Bound<'py, PyDict>> = Vec::new();
    for (time, bar) in source {
        let Some(start) = bucket(time, width, end_label) else {
            return Ok(None);
        };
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
