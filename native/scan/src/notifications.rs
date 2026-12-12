//! Release the SQLite transaction before invoking the webhook transport.
use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_storage::{notifications as store, open_wal};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;

pub(super) fn outcome(result: &Bound<'_, PyAny>) -> PyResult<store::Outcome> {
    Ok(match result.get_item(0)?.extract::<String>()?.as_str() {
        "accepted" => store::Outcome::Accepted,
        "unknown" => store::Outcome::Unknown,
        "http" => store::Outcome::Http(result.get_item(1)?.extract()?),
        "rejected" => store::Outcome::Rejected(result.get_item(1)?.extract()?),
        _ => {
            return Err(PyValueError::new_err(
                "invalid notification transport outcome",
            ))
        }
    })
}

#[pyfunction]
pub fn notification_recover(
    py: Python<'_>,
    path: PathBuf,
    now: f64,
    db_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| store::recover(&mut open_wal(&path)?, now))
        .map_err(|e| sqlite_error(db_error, e))
}

#[pyfunction]
pub fn notification_deliver(
    py: Python<'_>,
    path: PathBuf,
    now: f64,
    day: &str,
    send: &Bound<'_, PyAny>,
    clock: &Bound<'_, PyAny>,
    db_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    let item = py
        .allow_threads(|| store::claim(&mut open_wal(&path)?, now, day))
        .map_err(|e| sqlite_error(db_error, e))?;
    let Some(item) = item else { return Ok(()) };
    let result = send.call1((&item.secret, &item.config, &item.message, &item.event))?;
    let outcome = outcome(&result)?;
    let updated = clock.call0()?.extract()?;
    py.allow_threads(|| store::finish(&mut open_wal(&path)?, &item, outcome, now, updated))
        .map_err(|e| sqlite_error(db_error, e))
}

enum CollectError {
    Database(nas_market_history::Error),
    Format(PyErr),
}
impl From<nas_market_history::Error> for CollectError {
    fn from(error: nas_market_history::Error) -> Self {
        Self::Database(error)
    }
}

#[pyfunction]
pub fn notification_collect(
    py: Python<'_>,
    path: PathBuf,
    format: Py<PyAny>,
    db_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        store::collect(&mut open_wal(&path)?, |event| {
            Python::with_gil(|py| format.call1(py, (event,))?.extract(py))
                .map_err(CollectError::Format)
        })
    })
    .map_err(|e| match e {
        CollectError::Database(e) => sqlite_error(db_error, e),
        CollectError::Format(e) => e,
    })
}

#[pyfunction]
pub fn notification_message<'py>(
    py: Python<'py>,
    event: &Bound<'py, PyAny>,
    chart_url: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
    use nas_market_storage::notification_message::{message, stamp, Notice};
    use pyo3::{
        exceptions::{PyOSError, PyOverflowError, PyTypeError},
        types::{PyDict, PyFloat},
    };
    let get = |k| event.call_method1("get", (k, ""));
    let text = |v: &Bound<'py, PyAny>| -> PyResult<String> {
        v.call_method1("__format__", ("",))?.extract()
    };
    let preferred = |a, b| -> PyResult<String> {
        let v = get(a)?;
        if v.is_truthy()? {
            text(&v)
        } else {
            text(&get(b)?)
        }
    };
    let display_time = |k| -> PyResult<String> {
        let v = event.call_method1("get", (k,))?;
        let seconds = match py.get_type::<PyFloat>().call1((&v,)) {
            Ok(n) => Some(n.extract()?),
            Err(e)
                if e.is_instance_of::<PyTypeError>(py)
                    || e.is_instance_of::<PyValueError>(py)
                    || e.is_instance_of::<PyOverflowError>(py)
                    || e.is_instance_of::<PyOSError>(py) =>
            {
                None
            }
            Err(e) => return Err(e),
        };
        let formatted = stamp(seconds, "");
        if !formatted.is_empty() {
            return Ok(formatted);
        }
        let fallback = if v.is_truthy()? {
            v.str()?.to_string()
        } else {
            "—".into()
        };
        Ok(stamp(None, &fallback))
    };
    let confirmed = get("confirmation")?.eq("confirmed")?;
    let delayed = get("delivery_kind")?.eq("delayed")?;
    let symbol = get("symbol")?;
    let period = get("period")?;
    let symbol_text = text(&symbol)?;
    let name = preferred("name", "symbol")?;
    let period_text = text(&period)?;
    let candle = display_time("time")?;
    let detected = display_time("detected_at")?;
    let monitor = preferred("monitor_name", "monitor_id")?;
    let event_id = text(&get("event_id")?)?;
    let mode = event.call_method1("get", ("session_mode",))?;
    let link: String = chart_url.call1((symbol, period, mode))?.extract()?;
    let (title, body) = message(Notice {
        symbol: &symbol_text,
        name: &name,
        period: &period_text,
        confirmed,
        delayed,
        candle: &candle,
        detected: &detected,
        monitor: &monitor,
        event: &event_id,
        link: &link,
    });
    let out = PyDict::new(py);
    out.set_item("title", title)?;
    out.set_item("body", body)?;
    Ok(out)
}
