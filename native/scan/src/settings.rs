use crate::history::bind_sqlite;
use nas_market_history::Value;
use pyo3::{exceptions::PyOSError, prelude::*, types::PyBytes, IntoPyObjectExt};
use std::path::PathBuf;

// The HTTP layer validates public keys and serializes JSON exactly as V1 does.
#[pyfunction]
#[pyo3(signature=(database, key, payload=None, initialize=false))]
pub fn setting<'py>(
    py: Python<'py>,
    database: PathBuf,
    key: &str,
    payload: Option<&str>,
    initialize: bool,
) -> PyResult<Py<PyAny>> {
    bind_sqlite(py)?;
    let found = py
        .allow_threads(|| match payload {
            Some(json) => nas_market_settings::save(&database, key, json, initialize),
            None => nas_market_settings::read(&database, key),
        })
        .map_err(|e| PyOSError::new_err(e.to_string()))?;
    cell(py, found)
}

fn cell(py: Python<'_>, found: Option<Value>) -> PyResult<Py<PyAny>> {
    match found {
        None | Some(Value::Null) => Ok(py.None()),
        Some(Value::Text(s)) => s.into_py_any(py),
        Some(Value::Blob(b)) => Ok(PyBytes::new(py, &b).unbind().into_any()),
        Some(Value::Integer(i)) => i.into_py_any(py),
        Some(Value::Real(x)) => x.into_py_any(py),
    }
}

#[pyfunction]
pub fn drawing_workspace(
    py: Python<'_>,
    database: PathBuf,
    write: bool,
    edit: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        nas_market_settings::workspace(&database, write, |workspace, revision| {
            Python::with_gil(|py| {
                edit.call1(py, (cell(py, workspace)?, cell(py, revision)?))?
                    .extract::<(Py<PyAny>, Option<(String, String)>)>(py)
            })
        })
    })
    .map_err(|e| crate::history_write::sqlite_error(error, e))?
}
