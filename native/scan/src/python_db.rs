use pyo3::prelude::*;

/// Use the caller's connection so existing transactions, test stores and SQLite URI settings apply.
pub(crate) fn with_connection<'py, T>(
    factory: &Bound<'py, PyAny>,
    use_db: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<T>,
) -> PyResult<T> {
    let py = factory.py();
    let manager = factory.call0()?;
    let connection = manager.call_method0("__enter__")?;
    let result = use_db(&connection);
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
