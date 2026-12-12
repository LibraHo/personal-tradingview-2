use nas_market_history::{self as history, Value, Window};
use pyo3::{
    exceptions::{PyOSError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict, PyList, PyString},
};
use std::path::PathBuf;

// The Python writer and all in-process readers must share SQLite's WAL lock
// bookkeeping. Resolve rusqlite calls through the writer's extension API,
// including when CPython statically embeds SQLite without exporting symbols.
use history::ffi;
use std::ffi::{c_char, c_int};
use std::sync::OnceLock;
static SQLITE: OnceLock<(usize, bool)> = OnceLock::new();

/// # Safety
/// Called by SQLite with its process-lifetime extension API table.
#[no_mangle]
pub unsafe extern "C" fn sqlite3_extension_init(
    _: *mut ffi::sqlite3,
    _: *mut *mut c_char,
    api: *mut ffi::sqlite3_api_routines,
) -> c_int {
    if api.is_null() {
        return ffi::SQLITE_ERROR;
    }
    let &(owner, ready) =
        SQLITE.get_or_init(|| (api as usize, ffi::rusqlite_extension_init2(api).is_ok()));
    if ready && owner == api as usize {
        ffi::SQLITE_OK
    } else {
        ffi::SQLITE_ERROR
    }
}

#[pyfunction]
pub fn bind_sqlite(py: Python<'_>) -> PyResult<()> {
    if SQLITE.get().is_some_and(|entry| entry.1) {
        return Ok(());
    }
    let package = py.import("nasmarket_scan_native")?;
    let module = package
        .getattr("nasmarket_scan_native")
        .unwrap_or_else(|_| package.into_any());
    let path = module.getattr("__file__")?;
    // Only this temporary, empty connection enables extensions. Load the
    // already-imported market module by absolute path, then close it.
    let conn = py
        .import("sqlite3")?
        .call_method1("connect", (":memory:",))?;
    let loaded = conn
        .call_method1("enable_load_extension", (true,))
        .and_then(|_| conn.call_method1("load_extension", (path,)));
    conn.call_method0("close")?;
    loaded.map_err(|e| PyOSError::new_err(format!("cannot share Python SQLite: {e}")))?;
    if !SQLITE.get().is_some_and(|entry| entry.1) {
        return Err(PyOSError::new_err("SQLite API unavailable"));
    }
    Ok(())
}

#[pyfunction]
#[pyo3(signature=(database, scope, key, since, limit=None, before=None, through=None, batch=false, session=None))]
pub fn read_history<'py>(
    py: Python<'py>,
    database: PathBuf,
    scope: &str,
    key: (String, String, String),
    since: i64,
    limit: Option<i64>,
    before: Option<i64>,
    through: Option<i64>,
    batch: bool,
    session: Option<&crate::job_store::ScanJobSession>,
) -> PyResult<Bound<'py, PyAny>> {
    bind_sqlite(py)?;
    let window = match (limit, before, through) {
        (Some(limit), None, None) => Window::Recent { since, limit },
        (Some(limit), Some(before), None) => Window::Before {
            since,
            limit,
            before,
        },
        (None, None, Some(through)) => Window::Range { since, through },
        _ => return Err(PyValueError::new_err("invalid history window")),
    };
    let table = py
        .allow_threads(|| match session {
            Some(job) => job.0.with_active(&database, |db| match db {
                Some(conn) => history::read_window(conn, scope, &key.0, &key.1, &key.2, window),
                None => history::read(&database, scope, &key.0, &key.1, &key.2, window),
            }),
            None => history::read(&database, scope, &key.0, &key.1, &key.2, window),
        })
        .map_err(|e| PyOSError::new_err(e.to_string()))?;
    if batch {
        return Ok(Bound::new(
            py,
            crate::history_projection::HistoryBatch { table: Some(table) },
        )?
        .into_any());
    }
    let names: Vec<_> = table
        .columns
        .iter()
        .map(|key| PyString::new(py, key))
        .collect();
    let rows = PyList::empty(py);
    for values in table.rows {
        let bar = PyDict::new(py);
        for (name, value) in names.iter().zip(values) {
            match value {
                Value::Null => bar.set_item(name, py.None())?,
                Value::Integer(i) => bar.set_item(name, i)?,
                Value::Real(x) => bar.set_item(name, x)?,
                Value::Text(s) => bar.set_item(name, s)?,
                Value::Blob(b) => bar.set_item(name, PyBytes::new(py, &b))?,
            }
        }
        rows.append(bar)?;
    }
    Ok(rows.into_any())
}
