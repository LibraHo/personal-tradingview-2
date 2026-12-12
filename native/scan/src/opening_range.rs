//! First completed regular-session five-minute bar for a chart day.
use crate::{calendar::market_zone, plan_calendar::day};
use chrono::{NaiveDate, TimeZone};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyFloat},
};

#[pyfunction]
pub fn opening_times(us: bool, date: &str) -> Option<(i64, i64, i64, i64)> {
    let date = day(date)?;
    let timestamp = |d: NaiveDate, h, m| {
        Some(
            market_zone(us)
                .from_local_datetime(&d.and_hms_opt(h, m, 0)?)
                .earliest()?
                .timestamp(),
        )
    };
    Some((
        timestamp(date, 9, 30)?,
        timestamp(date, 9, 35)?,
        timestamp(date, if us { 16 } else { 15 }, 0)?,
        timestamp(date.succ_opt()?, 0, 0)? - 1,
    ))
}

#[pyfunction]
pub fn opening_bar<'py>(
    py: Python<'py>,
    rows: &Bound<'py, PyAny>,
    symbol: &str,
    times: &Bound<'py, PyDict>,
    label: &str,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let field = match label {
        "start" => "open_at",
        "end" => "confirmed_at",
        _ => {
            return Err(PyValueError::new_err(
                "OPENING_RANGE_BAR_LABEL 须为 start 或 end",
            ))
        }
    };
    first_bar(rows, &pyo3::types::PyString::new(py, symbol), times, field)
}

fn first_bar<'py>(
    rows: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    times: &Bound<'py, PyAny>,
    field: &str,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let py = rows.py();
    let stamp = times.get_item(field)?;
    for item in rows.try_iter()? {
        let row = item?;
        if !row.get_item("time")?.eq(&stamp)? {
            continue;
        }
        if !row.is_truthy()? {
            return Ok(None);
        }
        let number = py.get_type::<PyFloat>();
        let high: f64 = number.call1((row.get_item("high")?,))?.extract()?;
        let low: f64 = number.call1((row.get_item("low")?,))?.extract()?;
        if !high.is_finite() || !low.is_finite() || low <= 0.0 || high < low {
            return Err(PyValueError::new_err("开盘5分钟行情价格无效"));
        }
        let result = if let Ok(dict) = times.downcast_exact::<PyDict>() {
            dict.copy()?
        } else {
            crate::opening_session::copy_fields(times)?
        };
        result.set_item("symbol", symbol)?;
        result.set_item("high", high)?;
        result.set_item("low", low)?;
        result.set_item("source_time", &stamp)?;
        result.set_item("status", "ready")?;
        return Ok(Some(result));
    }
    Ok(None)
}

#[pyfunction]
pub fn opening_day_fields<'py>(
    symbol: &Bound<'py, PyAny>,
    day: &Bound<'py, PyAny>,
    fast: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = day.py();
    let us = symbol.call_method1("startswith", ("US.",))?.is_truthy()?;
    let fields = PyDict::new(py);
    fields.set_item("date", day)?;
    if !fast.is_none()
        && symbol.is_exact_instance_of::<pyo3::types::PyString>()
        && day.is_exact_instance_of::<pyo3::types::PyString>()
    {
        let value = fast.call1((us, day))?;
        if !value.is_none() {
            for (i, key) in ["open_at", "confirmed_at", "regular_end", "day_end"]
                .into_iter()
                .enumerate()
            {
                fields.set_item(key, value.get_item(i)?)?;
            }
            return Ok(fields);
        }
    }
    // strptime also accepts non-zero-padded dates and raises specific diagnostics for invalid dates.
    let dt = py.import("datetime")?;
    let zone = py.import("zoneinfo")?.call_method1(
        "ZoneInfo",
        (if us {
            "America/New_York"
        } else {
            "Asia/Shanghai"
        },),
    )?;
    let naive = dt
        .getattr("datetime")?
        .call_method1("strptime", (day, "%Y-%m-%d"))?;
    let tz = PyDict::new(py);
    tz.set_item("tzinfo", zone)?;
    let midnight = naive.call_method("replace", (), Some(&tz))?;
    let stamp = |t: Bound<'py, PyAny>| {
        py.get_type::<pyo3::types::PyInt>()
            .call1((t.call_method0("timestamp")?,))
    };
    for (key, h, m) in [
        ("open_at", 9, 30),
        ("confirmed_at", 9, 35),
        ("regular_end", if us { 16 } else { 15 }, 0),
    ] {
        let opts = PyDict::new(py);
        opts.set_item("hour", h)?;
        if m != 0 {
            opts.set_item("minute", m)?;
        }
        fields.set_item(
            key,
            stamp(midnight.call_method("replace", (), Some(&opts))?)?,
        )?;
    }
    fields.set_item(
        "day_end",
        stamp(midnight.add(dt.call_method1("timedelta", (1,))?)?)?.sub(1)?,
    )?;
    Ok(fields)
}

#[pyfunction]
pub fn opening_select<'py>(
    rows: &Bound<'py, PyAny>,
    symbol: &Bound<'py, PyAny>,
    times: &Bound<'py, PyAny>,
    label: &Bound<'py, PyAny>,
    fast: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = rows.py();
    let label = if label.is_truthy()? {
        label.clone()
    } else {
        py.import("os")?
            .call_method1("getenv", ("OPENING_RANGE_BAR_LABEL", "end"))?
    };
    if !fast.is_none()
        && symbol.is_exact_instance_of::<pyo3::types::PyString>()
        && label.is_exact_instance_of::<pyo3::types::PyString>()
        && times.is_exact_instance_of::<PyDict>()
    {
        return fast.call1((rows, symbol, times, &label));
    }
    let labels = pyo3::types::PySet::new(py, ["start", "end"])?;
    if !labels.contains(&label)? {
        return Err(PyValueError::new_err(
            "OPENING_RANGE_BAR_LABEL 须为 start 或 end",
        ));
    }
    let field = if label.eq("start")? {
        "open_at"
    } else {
        "confirmed_at"
    };
    Ok(first_bar(rows, symbol, times, field)?
        .map_or_else(|| py.None().into_bound(py), |v| v.into_any()))
}
