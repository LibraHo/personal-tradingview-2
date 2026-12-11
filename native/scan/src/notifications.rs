//! Release the SQLite transaction before invoking the webhook transport.
use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_storage::{notifications as store, open_wal};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;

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
    let outcome = match result.get_item(0)?.extract::<String>()?.as_str() {
        "accepted" => store::Outcome::Accepted,
        "unknown" => store::Outcome::Unknown,
        "http" => store::Outcome::Http(result.get_item(1)?.extract()?),
        "rejected" => store::Outcome::Rejected(result.get_item(1)?.extract()?),
        _ => {
            return Err(PyValueError::new_err(
                "invalid notification transport outcome",
            ))
        }
    };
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
