//! US order timestamps default to exchange time. Age limits are checked by
//! each caller. Unreadable timestamps must never look like a fresh quote.
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::America::New_York;
use pyo3::{
    exceptions::{PyOSError, PyOverflowError, PyTypeError, PyValueError},
    prelude::*,
};

fn day(value: &str) -> Option<chrono::NaiveDate> {
    if value.starts_with("0000-") {
        return None;
    }
    crate::calendar::canonical_day(value)
}

fn canonical_stamp(raw: &str) -> Option<f64> {
    let bytes = raw.as_bytes();
    if !matches!(bytes.len(), 19 | 20 | 25)
        || !matches!(bytes[10], b' ' | b'T')
        || bytes[13] != b':'
        || bytes[16] != b':'
        || !bytes[..19]
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16) || b.is_ascii_digit())
    {
        return None;
    }
    let date = day(raw.get(..10)?)?;
    let pair = |i: usize| u32::from(bytes[i] - b'0') * 10 + u32::from(bytes[i + 1] - b'0');
    let stamp = NaiveDateTime::new(
        date,
        chrono::NaiveTime::from_hms_opt(pair(11), pair(14), pair(17))?,
    );
    if bytes.len() == 19 {
        return Some(New_York.from_local_datetime(&stamp).earliest()?.timestamp() as f64);
    }
    if bytes.len() == 20 && bytes[19] == b'Z' {
        return Some(stamp.and_utc().timestamp() as f64);
    }
    if bytes.len() == 25 && matches!(bytes[19], b'+' | b'-') && bytes[22] == b':' {
        return DateTime::parse_from_rfc3339(raw)
            .ok()
            .map(|v| v.timestamp() as f64);
    }
    None
}

fn parse_stamp(value: &Bound<'_, PyAny>, normalize_z: bool) -> PyResult<f64> {
    let py = value.py();
    let raw = value.str()?;
    let text = raw.extract::<String>()?;
    // For the book, let the host ISO parser decide whether a trailing Z is accepted.
    if normalize_z || !text.ends_with('Z') {
        if let Some(stamp) = canonical_stamp(&text) {
            return Ok(stamp);
        }
    }
    // Preserve imported timestamps with fractional seconds, ISO weeks, or a
    // wall time that falls inside a daylight-saving gap.
    let normalized = if normalize_z {
        raw.call_method1("replace", ("Z", "+00:00"))?
    } else {
        raw.into_any()
    };
    let mut dt = py
        .import("datetime")?
        .getattr("datetime")?
        .call_method1("fromisoformat", (normalized,))?;
    if dt.getattr("tzinfo")?.is_none() {
        let args = pyo3::types::PyDict::new(py);
        args.set_item(
            "tzinfo",
            py.import("zoneinfo")?
                .call_method1("ZoneInfo", ("America/New_York",))?,
        )?;
        dt = dt.call_method("replace", (), Some(&args))?;
    }
    dt.call_method0("timestamp")?.extract()
}

fn optional_stamp(timestamp: &Bound<'_, PyAny>, normalize_z: bool) -> PyResult<Option<f64>> {
    let py = timestamp.py();
    match parse_stamp(timestamp, normalize_z) {
        Ok(stamp) => Ok(Some(stamp)),
        Err(e)
            if e.is_instance_of::<PyValueError>(py)
                || e.is_instance_of::<PyOSError>(py)
                || e.is_instance_of::<PyOverflowError>(py) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[pyfunction]
pub fn quote_age_seconds(timestamp: &Bound<'_, PyAny>) -> PyResult<f64> {
    let Some(stamp) = optional_stamp(timestamp, true)? else {
        return Ok(f64::INFINITY);
    };
    Ok(timestamp
        .py()
        .import("time")?
        .call_method0("time")?
        .extract::<f64>()?
        - stamp)
}

#[pyfunction]
pub fn us_book_timestamp(value: &Bound<'_, PyAny>) -> PyResult<Option<f64>> {
    if !value.is_truthy()? || value.eq("N/A")? {
        return Ok(None);
    }
    optional_stamp(value, false)
}

#[pyfunction]
pub fn option_expired(value: &Bound<'_, PyAny>) -> PyResult<bool> {
    let py = value.py();
    let today = DateTime::<Utc>::from(std::time::SystemTime::now())
        .with_timezone(&New_York)
        .date_naive();
    if let Some(date) = value.extract::<String>().ok().and_then(|v| day(&v)) {
        return Ok(date < today);
    }
    let parsed = py
        .import("datetime")?
        .getattr("datetime")?
        .call_method1("strptime", (value, "%Y-%m-%d"));
    match parsed {
        Ok(date) => date
            .call_method0("date")?
            .call_method0("isoformat")?
            .lt(today.to_string()),
        Err(e) if e.is_instance_of::<PyValueError>(py) || e.is_instance_of::<PyTypeError>(py) => {
            Err(crate::order_preview::denied(
                &py.import("app.trading")?.getattr("TradeError")?,
                "无法确认期权到期日",
            ))
        }
        Err(e) => Err(e),
    }
}
