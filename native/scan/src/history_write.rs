use crate::history::bind_sqlite;
use nas_market_history::{self as history, Value};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyDict, PyFloat, PyInt, PyList, PySet, PyString, PyTuple},
};
use std::path::PathBuf;

// Unknown objects, including registered adapters and non-native ints, go through
// sqlite3's parameter binder before any native connection or transaction opens.
pub(crate) fn value(obj: &Bound<'_, PyAny>) -> Option<Value> {
    if obj.is_none() {
        Some(Value::Null)
    } else if let Ok(v) = obj.downcast_exact::<PyFloat>() {
        Some(Value::Real(v.value()))
    } else if obj.is_exact_instance_of::<PyInt>() {
        obj.extract().ok().map(Value::Integer)
    } else if obj.is_exact_instance_of::<PyString>() {
        obj.extract().ok().map(Value::Text)
    } else if let Ok(b) = obj.downcast_exact::<PyBytes>() {
        Some(Value::Blob(b.as_bytes().to_vec()))
    } else {
        None
    }
}

#[pyfunction]
pub fn write_history(
    py: Python<'_>,
    database: PathBuf,
    rows: &Bound<'_, PyList>,
    database_error: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    let mut batch = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.downcast::<PyTuple>()?;
        let mut record = [const { Value::Null }; 13];
        if row.len() != record.len() {
            return Ok(false);
        }
        for (cell, dest) in row.iter().zip(&mut record) {
            let Some(v) = value(&cell) else {
                return Ok(false);
            };
            *dest = v;
        }
        batch.push(record);
    }
    bind_sqlite(py)?;
    py.allow_threads(|| history::write(&database, &batch))
        .map_err(|error| sqlite_error(database_error, error))?;
    Ok(true)
}

pub(crate) fn sqlite_error(factory: &Bound<'_, PyAny>, error: history::Error) -> PyErr {
    let code = error.sqlite_error().map(|e| e.extended_code);
    match factory.call1((code, error.to_string())) {
        Ok(exc) => PyErr::from_value(exc),
        Err(exc) => exc,
    }
}

/// A registered DB-API adapter can change the stored representation of a built-in type.
pub(crate) fn builtin_adapters(py: Python<'_>) -> PyResult<bool> {
    has_adapters(
        py,
        [
            py.get_type::<PyInt>(),
            py.get_type::<PyFloat>(),
            py.get_type::<PyString>(),
            py.get_type::<PyBytes>(),
            py.None().bind(py).get_type(),
        ],
    )
}

pub(crate) fn has_adapters<'py>(
    py: Python<'py>,
    kinds: impl IntoIterator<Item = Bound<'py, pyo3::types::PyType>>,
) -> PyResult<bool> {
    let sqlite = py.import("sqlite3")?;
    let protocol = sqlite.getattr("PrepareProtocol")?;
    let adapters = sqlite.getattr("adapters")?;
    for kind in kinds {
        if adapters.contains((kind, &protocol))? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[pyfunction]
pub fn persist_bars(
    py: Python<'_>,
    app: &Bound<'_, PyAny>,
    key: &Bound<'_, PyAny>,
    bars: &Bound<'_, PyAny>,
) -> PyResult<()> {
    if !bars.is_truthy()? {
        return Ok(());
    }
    let scope = app.call_method1("scope_for", (key.get_item(0)?, key.get_item(1)?))?;
    let default_source = scope.extract::<String>()?;
    let default_source = default_source
        .split('/')
        .next()
        .unwrap_or("")
        .split('~')
        .next()
        .unwrap_or("");
    let times = PyList::empty(py);
    for bar in bars.try_iter()? {
        times.append(bar?.get_item("time")?)?;
    }
    times.sort()?;
    let tail = PySet::new(
        py,
        times
            .get_slice(times.len().saturating_sub(8), times.len())
            .iter(),
    )?;
    let dumps = app.getattr("json")?.getattr("dumps")?;
    let options = PyDict::new(py);
    options.set_item("allow_nan", false)?;
    let rows = PyList::empty(py);
    for bar in bars.try_iter()? {
        let bar = bar?;
        let mut cells = vec![scope.clone()];
        for part in key.try_iter()? {
            cells.push(part?);
        }
        for name in ["time", "open", "high", "low", "close", "volume", "turnover"] {
            cells.push(bar.get_item(name)?);
        }
        let extra = bar.call_method1("get", ("fields",))?;
        let fields = if extra.is_truthy()? {
            py.get_type::<PyDict>().call1((extra,))?
        } else {
            PyDict::new(py).into_any()
        };
        if tail.contains(bar.get_item("time")?)?
            && bar.call_method1("get", ("observed_at",))?.is_truthy()?
        {
            fields.set_item("_observed_at", bar.get_item("observed_at")?)?;
        }
        cells.push(if fields.is_truthy()? {
            dumps.call((fields,), Some(&options))?
        } else {
            py.None().into_bound(py)
        });
        let provider = bar.call_method1("get", ("provider",))?;
        cells.push(if provider.is_truthy()? {
            provider
        } else {
            PyString::new(py, default_source).into_any()
        });
        rows.append(PyTuple::new(py, cells)?)?;
    }
    let cache = app.getattr("native_cache")?;
    let writer = cache.getattr("write_local")?;
    if !writer.is_none()
        && !builtin_adapters(py)?
        && writer
            .call1((app.getattr("DB")?, &rows, cache.getattr("database_error")?))?
            .is_truthy()?
    {
        return Ok(());
    }
    crate::python_db::with_connection(&app.getattr("connect_db")?, |db| {
        db.call_method1("executemany", (history::UPSERT, rows))?;
        Ok(())
    })
}
