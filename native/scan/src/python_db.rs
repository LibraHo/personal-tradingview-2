use pyo3::prelude::*;

/// Use the caller's connection so existing transactions, test stores and SQLite URI settings apply.
pub(crate) fn with_connection<'py, T>(
    factory: &Bound<'py, PyAny>,
    use_db: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<T>,
) -> PyResult<T> {
    with_manager(&factory.call0()?, use_db)
}

pub(crate) fn with_manager<'py, T>(
    manager: &Bound<'py, PyAny>,
    operation: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<T>,
) -> PyResult<T> {
    let py = manager.py();
    let connection = manager.call_method0("__enter__")?;
    let result = operation(&connection);
    match &result {
        Ok(_) => {
            manager.call_method1("__exit__", (py.None(), py.None(), py.None()))?;
        }
        Err(e) => {
            manager.call_method1("__exit__", (e.get_type(py), e.value(py), e.traceback(py)))?;
        }
    }
    result
}
