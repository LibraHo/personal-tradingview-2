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
    let stamp = times.as_any().get_item(field)?;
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
        let result = times.copy()?;
        result.set_item("symbol", symbol)?;
        result.set_item("high", high)?;
        result.set_item("low", low)?;
        result.set_item("source_time", &stamp)?;
        result.set_item("status", "ready")?;
        return Ok(Some(result));
    }
    Ok(None)
}
