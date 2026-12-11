use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_history::Value;
use nas_market_storage::{jobs, with_job_connection, JobSession};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyList, PyTuple},
    IntoPyObjectExt,
};
use std::path::PathBuf;

fn cell(py: Python<'_>, value: Value) -> PyResult<Py<PyAny>> {
    match value {
        Value::Text(s) => s.into_py_any(py),
        Value::Null => Ok(py.None()),
        Value::Blob(b) => Ok(PyBytes::new(py, &b).unbind().into_any()),
        Value::Integer(i) => i.into_py_any(py),
        Value::Real(v) => v.into_py_any(py),
    }
}

#[pyclass(frozen)]
pub struct ScanJobSession(JobSession);

#[pymethods]
impl ScanJobSession {
    #[new]
    fn new() -> Self {
        Self(JobSession::default())
    }

    fn close(&self, py: Python<'_>) {
        py.allow_threads(|| self.0.close())
    }
}

#[pyfunction]
#[pyo3(signature=(database,id,error,session=None))]
pub fn job_checkpoint<'py>(
    py: Python<'py>,
    database: PathBuf,
    id: &str,
    error: &Bound<'py, PyAny>,
    session: Option<&ScanJobSession>,
) -> PyResult<Option<Bound<'py, PyTuple>>> {
    bind_sqlite(py)?;
    let checkpoint = py
        .allow_threads(|| {
            with_job_connection(&database, session.map(|s| &s.0), |db| jobs::read(db, id))
        })
        .map_err(|e| sqlite_error(error, e))?;
    let Some(found) = checkpoint else {
        return Ok(None);
    };
    let pending = PyList::empty(py);
    for v in found.pending {
        pending.append(cell(py, v)?)?;
    }
    Ok(Some(PyTuple::new(
        py,
        [
            cell(py, found.job)?,
            cell(py, found.progress)?,
            pending.into_any().unbind(),
        ],
    )?))
}

#[pyfunction]
#[pyo3(signature=(database,id,monitor,progress,result,error,session=None))]
pub fn save_job_progress(
    py: Python<'_>,
    database: PathBuf,
    id: &str,
    monitor: Option<&str>,
    progress: &str,
    result: Option<(i64, String)>,
    error: &Bound<'_, PyAny>,
    session: Option<&ScanJobSession>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        with_job_connection(&database, session.map(|s| &s.0), |db| {
            jobs::save_progress(
                db,
                id,
                monitor,
                progress,
                result.as_ref().map(|(i, s)| (*i, s.as_str())),
            )
        })
    })
    .map_err(|e| sqlite_error(error, e))
}
