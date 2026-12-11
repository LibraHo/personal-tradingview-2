use crate::history::bind_sqlite;
use nas_market_history::{self as history, Value};
use pyo3::{
    prelude::*,
    types::{PyBytes, PyFloat, PyInt, PyList, PyString, PyTuple},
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
