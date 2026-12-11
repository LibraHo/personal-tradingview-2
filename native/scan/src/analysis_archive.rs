use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_history::Error;
use nas_market_storage::reports as store;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::path::PathBuf;

#[pyclass(frozen)]
pub struct ReportArchive {
    path: PathBuf,
    market: bool,
    database_error: Py<PyAny>,
}

impl ReportArchive {
    fn run<T: Send>(
        &self,
        py: Python<'_>,
        action: impl FnOnce(&std::path::Path, bool) -> Result<T, Error> + Send,
    ) -> PyResult<T> {
        py.allow_threads(|| action(&self.path, self.market))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))
    }
}

#[pymethods]
impl ReportArchive {
    #[new]
    fn new(
        py: Python<'_>,
        path: PathBuf,
        market: bool,
        database_error: Py<PyAny>,
    ) -> PyResult<Self> {
        bind_sqlite(py)?;
        Ok(Self {
            path,
            market,
            database_error,
        })
    }

    fn save(&self, py: Python<'_>, fields: [String; 8]) -> PyResult<()> {
        self.run(py, |path, market| {
            store::save(
                &store::open(path, market)?,
                fields.each_ref().map(String::as_str),
            )
        })
    }

    fn page<'py>(&self, py: Python<'py>, owner: &str, before: i64) -> PyResult<Bound<'py, PyDict>> {
        let (rows, next) = self.run(py, |path, market| {
            store::page(&store::open(path, market)?, owner, before)
        })?;
        let reports = PyList::empty(py);
        for row in rows {
            let item = PyDict::new(py);
            item.set_item("seq", row.seq)?;
            for (key, value) in ["id", "symbol", "period", "mode", "started", "completed"]
                .iter()
                .zip(row.fields)
            {
                item.set_item(key, value)?;
            }
            reports.append(item)?;
        }
        let result = PyDict::new(py);
        result.set_item("reports", reports)?;
        result.set_item("next", next)?;
        Ok(result)
    }

    fn get(&self, py: Python<'_>, owner: &str, job: &str) -> PyResult<Option<String>> {
        self.run(py, |path, market| {
            store::get(&store::open(path, market)?, owner, job)
        })
    }
}
