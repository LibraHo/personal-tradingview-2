//! Ranked directory snapshot shared across keystrokes until the SQLite version or TTL changes.
use nas_market_storage::directory::{self, Row};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

#[pyclass(frozen)]
pub struct SymbolDirectory {
    rows: Vec<Row>,
}

#[pymethods]
impl SymbolDirectory {
    #[new]
    pub(crate) fn new(rows: Vec<Row>) -> Self {
        Self { rows }
    }

    fn search<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        limit: usize,
    ) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(py);
        for hit in py.allow_threads(|| directory::search(&self.rows, query, limit)) {
            let item = PyDict::new(py);
            item.set_item("symbol", hit.symbol)?;
            item.set_item("name", hit.name)?;
            item.set_item("kind", hit.kind)?;
            out.append(item)?;
        }
        Ok(out)
    }
}
