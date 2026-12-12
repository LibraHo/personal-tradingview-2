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

/// SQLite connection factories retain their URI, adapters, row factory, and transaction scope.
#[pyclass(frozen)]
pub struct ConnectedReportArchive {
    factory: Py<PyAny>,
}

#[pymethods]
impl ConnectedReportArchive {
    #[new]
    fn new(factory: Py<PyAny>) -> Self {
        Self { factory }
    }

    fn save(&self, py: Python<'_>, fields: &Bound<'_, PyAny>) -> PyResult<()> {
        self.with_db(py, |db| {
            db.call_method1("execute", (store::INSERT, fields))?;
            Ok(())
        })
    }

    fn get<'py>(
        &self,
        py: Python<'py>,
        owner: &Bound<'py, PyAny>,
        job: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.with_db(py, |db| {
            let row = db
                .call_method1("execute", (store::GET, (owner, job)))?
                .call_method0("fetchone")?;
            if row.is_truthy()? {
                row.get_item(0)
            } else {
                Ok(py.None().into_bound(py))
            }
        })
    }

    fn page<'py>(
        &self,
        py: Python<'py>,
        owner: &Bound<'py, PyAny>,
        before: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let rows = self.with_db(py, |db| {
            db.call_method1("execute", (store::PAGE, (owner, before)))?
                .call_method0("fetchall")
        })?;
        let dict = py.import("builtins")?.getattr("dict")?;
        let reports = PyList::empty(py);
        for row in rows.try_iter()?.take(30) {
            reports.append(dict.call1((row?,))?)?;
        }
        let result = PyDict::new(py);
        result.set_item("reports", reports)?;
        result.set_item(
            "next",
            if rows.len()? > 30 {
                rows.get_item(29)?.get_item("seq")?
            } else {
                py.None().into_bound(py)
            },
        )?;
        Ok(result)
    }
}

impl ConnectedReportArchive {
    fn with_db<'py, T>(
        &self,
        py: Python<'py>,
        f: impl FnOnce(&Bound<'py, PyAny>) -> PyResult<T>,
    ) -> PyResult<T> {
        crate::python_db::with_connection(self.factory.bind(py), |db| {
            db.call_method1("execute", (store::TABLE,))?;
            db.call_method1("execute", (store::INDEX,))?;
            f(db)
        })
    }
}

#[pyfunction]
pub fn analysis_archive_owner(token: &Bound<'_, PyAny>) -> PyResult<String> {
    Ok(nas_market_trading::sha256_hex(
        token.call_method0("encode")?.extract()?,
    ))
}
