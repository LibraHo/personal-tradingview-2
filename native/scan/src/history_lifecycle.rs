use crate::{history::bind_sqlite, history_write::sqlite_error, job_store::cell};
use nas_market_history::lifecycle::{self, Cutoffs};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::{collections::HashMap, fs, io, path::PathBuf};

#[pyfunction]
pub fn initialize_history(
    py: Python<'_>,
    database: PathBuf,
    database_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| lifecycle::initialize(&database))
        .map_err(|e| sqlite_error(database_error, e))
}

#[pyfunction]
pub fn prune_history(
    py: Python<'_>,
    database: PathBuf,
    oldest_revision: &str,
    browsed: f64,
    intraday: i64,
    cn_volume: i64,
    daily: i64,
    long: i64,
    database_error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        lifecycle::prune(
            &database,
            oldest_revision,
            Cutoffs {
                browsed,
                intraday,
                cn_volume,
                daily,
                long,
            },
        )
    })
    .map_err(|e| sqlite_error(database_error, e))
}

#[pyfunction]
pub fn history_status<'py>(
    py: Python<'py>,
    database: PathBuf,
    symbol: &str,
    scopes: HashMap<String, String>,
    order: Vec<String>,
    database_error: &Bound<'py, PyAny>,
) -> PyResult<(i64, Bound<'py, PyList>, u64)> {
    bind_sqlite(py)?;
    let (count, table) = py
        .allow_threads(|| lifecycle::status(&database, symbol, &scopes, &order))
        .map_err(|e| sqlite_error(database_error, e))?;
    let mut wal = database.clone().into_os_string();
    wal.push("-wal");
    let mut bytes = 0;
    for path in [database, PathBuf::from(wal)] {
        match fs::metadata(path) {
            Ok(info) => bytes += info.len(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    let rows = PyList::empty(py);
    for values in table.rows {
        let row = PyDict::new(py);
        for (name, value) in table.columns.iter().zip(values) {
            row.set_item(name, cell(py, value)?)?;
        }
        rows.append(row)?;
    }
    Ok((count, rows, bytes))
}

#[pyfunction]
pub fn sync_state(
    py: Python<'_>,
    path: PathBuf,
    key: [String; 4],
    error: &Bound<'_, PyAny>,
) -> PyResult<(bool, Py<PyAny>, Py<PyAny>, Py<PyAny>)> {
    bind_sqlite(py)?;
    let (found, days, success, latest) = py
        .allow_threads(|| nas_market_history::coverage::state(&path, &key))
        .map_err(|e| sqlite_error(error, e))?;
    Ok((
        found,
        cell(py, days)?,
        cell(py, success)?,
        cell(py, latest)?,
    ))
}
#[pyfunction]
pub fn save_sync_state(
    py: Python<'_>,
    path: PathBuf,
    key: [String; 4],
    days: i64,
    now: f64,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| nas_market_history::coverage::save(&path, &key, days, now))
        .map_err(|e| sqlite_error(error, e))
}
#[pyfunction]
pub fn remember_window(
    py: Python<'_>,
    path: PathBuf,
    key: [String; 4],
    start: i64,
    end: i64,
    now: f64,
    error: &Bound<'_, PyAny>,
) -> PyResult<()> {
    bind_sqlite(py)?;
    py.allow_threads(|| nas_market_history::coverage::remember(&path, &key, start, end, now))
        .map_err(|e| sqlite_error(error, e))
}
#[pyfunction]
pub fn covering_start(
    py: Python<'_>,
    path: PathBuf,
    key: [String; 4],
    start: i64,
    end: i64,
    checked: f64,
    error: &Bound<'_, PyAny>,
) -> PyResult<Option<i64>> {
    bind_sqlite(py)?;
    py.allow_threads(|| {
        nas_market_history::coverage::covering_start(&path, &key, start, end, checked)
    })
    .map_err(|e| sqlite_error(error, e))
}
#[pyfunction]
pub fn history_page_days(
    period: &str,
    us: bool,
    mode: &str,
    limit: i64,
    scan: bool,
    expansion: i64,
    available: i64,
) -> Option<i64> {
    nas_market_history::coverage::page_days(period, us, mode, limit, scan, expansion, available)
}
