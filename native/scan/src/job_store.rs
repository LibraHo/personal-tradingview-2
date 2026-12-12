use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_history::Value;
use nas_market_storage::{jobs, with_job_connection, JobSession};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyList, PyTuple},
    IntoPyObjectExt,
};
use std::path::PathBuf;

pub(crate) fn cell(py: Python<'_>, value: Value) -> PyResult<Py<PyAny>> {
    match value {
        Value::Text(s) => s.into_py_any(py),
        Value::Null => Ok(py.None()),
        Value::Blob(b) => Ok(PyBytes::new(py, &b).unbind().into_any()),
        Value::Integer(i) => i.into_py_any(py),
        Value::Real(v) => v.into_py_any(py),
    }
}

#[pyclass(frozen)]
pub struct ScanJobSession(pub(crate) JobSession);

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
    checkpoint_parts(py, checkpoint)
}

fn checkpoint_parts<'py>(
    py: Python<'py>,
    checkpoint: Option<jobs::Checkpoint>,
) -> PyResult<Option<Bound<'py, PyTuple>>> {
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

#[pyfunction]
#[pyo3(signature=(database,id,monitor,job,updated,summary,error,session=None))]
pub fn save_job_checkpoint(
    py: Python<'_>,
    database: PathBuf,
    id: &str,
    monitor: Option<&str>,
    job: &str,
    updated: &Bound<'_, PyAny>,
    summary: &Bound<'_, PyTuple>,
    error: &Bound<'_, PyAny>,
    session: Option<&ScanJobSession>,
) -> PyResult<Py<PyAny>> {
    let Some(updated) = crate::history_write::value(updated) else {
        return Ok(py.NotImplemented());
    };
    let mut history = [const { Value::Null }; 7];
    if summary.len() != history.len() {
        return Ok(py.NotImplemented());
    }
    for (field, dest) in summary.iter().zip(&mut history) {
        let Some(value) = crate::history_write::value(&field) else {
            return Ok(py.NotImplemented());
        };
        *dest = value;
    }
    bind_sqlite(py)?;
    let result = py
        .allow_threads(|| {
            with_job_connection(&database, session.map(|s| &s.0), |db| {
                jobs::save_checkpoint(db, id, monitor, job, &updated, &history)
            })
        })
        .map_err(|e| sqlite_error(error, e))?;
    match result {
        jobs::SaveOutcome::Written => true.into_py_any(py),
        jobs::SaveOutcome::Deleted(checkpoint) => checkpoint_parts(py, checkpoint)?.into_py_any(py),
    }
}

#[pyfunction]
#[pyo3(signature=(database,id,error,session=None))]
pub fn job_control_state(
    py: Python<'_>,
    database: PathBuf,
    id: &str,
    error: &Bound<'_, PyAny>,
    session: Option<&ScanJobSession>,
) -> PyResult<Option<(Py<PyAny>, Py<PyAny>)>> {
    bind_sqlite(py)?;
    let row = py
        .allow_threads(|| {
            with_job_connection(&database, session.map(|s| &s.0), |db| {
                jobs::control_state(db, id)
            })
        })
        .map_err(|e| sqlite_error(error, e))?;
    row.map(|(state, controls)| Ok((cell(py, state)?, cell(py, controls)?)))
        .transpose()
}

#[pyfunction]
pub fn job_command<'py>(
    py: Python<'py>,
    job: &Bound<'py, pyo3::types::PyDict>,
    state: &str,
    action: &str,
    now: &Bound<'py, PyAny>,
    conflict: &Bound<'py, PyAny>,
) -> PyResult<bool> {
    let next =
        jobs::command(state, action).map_err(|message| match conflict.call1((message,)) {
            Ok(error) => PyErr::from_value(error),
            Err(error) => error,
        })?;
    let Some(next) = next else { return Ok(false) };
    job.set_item("status", next)?;
    match next {
        "queued" => {
            job.set_item("phase", next)?;
            job.set_item("queued_at", now)?;
            job.set_item("finished", py.None())?;
            job.set_item("error", py.None())?;
        }
        "paused" => {
            job.set_item("phase", next)?;
            job.set_item("paused_at", now)?;
        }
        "cancelled" => {
            job.set_item("phase", next)?;
            job.set_item("finished", now)?;
        }
        _ => (),
    }
    Ok(true)
}

#[pyfunction]
#[pyo3(signature=(database,query,error,cutoff=None,session=None))]
pub fn job_queue_rows<'py>(
    py: Python<'py>,
    database: PathBuf,
    query: &str,
    error: &Bound<'py, PyAny>,
    cutoff: Option<f64>,
    session: Option<&ScanJobSession>,
) -> PyResult<Bound<'py, PyList>> {
    let query = match (query, cutoff) {
        ("recovery", Some(cutoff)) => jobs::QueueQuery::Recovery { cutoff },
        ("startup", None) => jobs::QueueQuery::Startup,
        ("positions", None) => jobs::QueueQuery::Positions,
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "invalid scan queue query",
            ))
        }
    };
    bind_sqlite(py)?;
    let rows = py
        .allow_threads(|| {
            with_job_connection(&database, session.map(|s| &s.0), |db| {
                jobs::queue_rows(db, query)
            })
        })
        .map_err(|e| sqlite_error(error, e))?;
    let result = PyList::empty(py);
    for row in rows {
        let values = row
            .into_iter()
            .map(|v| cell(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        result.append(PyTuple::new(py, values)?)?;
    }
    Ok(result)
}
