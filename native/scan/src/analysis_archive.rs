use crate::{history::bind_sqlite, history_write::sqlite_error};
use nas_market_history::Error;
use nas_market_storage::reports as store;
use pyo3::{
    prelude::*,
    types::{PyDict, PyInt, PyList, PyString},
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

type Obj<'py> = Bound<'py, PyAny>;

/// Resolve the current database for each job. Only ordinary files may bypass
/// the caller's connection factory and use a separate native connection.
#[pyclass(subclass, frozen)]
pub struct AnalysisArchive {
    host: Py<PyAny>,
    #[pyo3(get)]
    connect_db: Py<PyAny>,
    #[pyo3(get)]
    database_path: Py<PyAny>,
    #[pyo3(get)]
    market: bool,
}

impl AnalysisArchive {
    fn store<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        let provider = self.database_path.bind(py);
        if !provider.is_none() {
            let path = provider.call0()?;
            if path.is_truthy()? {
                let name = path.str()?.extract::<String>()?;
                if name != ":memory:"
                    && !name.starts_with("file:")
                    && (self.market || !name.contains(['%', '?', '#']))
                    && !crate::history_write::has_adapters(
                        py,
                        [py.get_type::<PyString>(), py.get_type::<PyInt>()],
                    )?
                {
                    let error = self.host.bind(py).getattr("database_error")?.unbind();
                    let db = ReportArchive::new(py, path.extract()?, self.market, error)?;
                    return Ok(Bound::new(py, db)?.into_any());
                }
            }
        }
        let db = ConnectedReportArchive::new(self.connect_db.clone_ref(py));
        Ok(Bound::new(py, db)?.into_any())
    }
}

#[pymethods]
impl AnalysisArchive {
    #[new]
    fn new(host: Py<PyAny>, connect_db: Py<PyAny>, database_path: Py<PyAny>, market: bool) -> Self {
        Self {
            host,
            connect_db,
            database_path,
            market,
        }
    }

    #[staticmethod]
    fn owner(token: &Obj<'_>) -> PyResult<String> {
        analysis_archive_owner(token)
    }

    fn save<'py>(
        &self,
        token: &Obj<'py>,
        job_id: &Obj<'py>,
        chart: &Obj<'py>,
        started: &Obj<'py>,
        report: &Obj<'py>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let py = token.py();
        let completed = self.host.bind(py).call_method0("timestamp")?;
        let result = PyDict::new(py);
        result.call_method1("update", (report,))?;
        result.set_item("started", started)?;
        result.set_item("completed", &completed)?;
        let kwargs = PyDict::new(py);
        kwargs.set_item("ensure_ascii", false)?;
        let payload = py
            .import("json")?
            .call_method("dumps", (&result,), Some(&kwargs))?;
        let fields = (
            Self::owner(token)?,
            job_id,
            chart.getattr("symbol")?,
            chart.getattr("period")?,
            chart.getattr("mode")?,
            started,
            completed,
            payload,
        );
        self.store(py)?.call_method1("save", (fields,))?;
        Ok(result)
    }

    fn page<'py>(&self, token: &Obj<'py>, before: &Obj<'py>) -> PyResult<Obj<'py>> {
        self.store(token.py())?
            .call_method1("page", (Self::owner(token)?, before))
    }

    fn get<'py>(&self, token: &Obj<'py>, job_id: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = token.py();
        let payload = self
            .store(py)?
            .call_method1("get", (Self::owner(token)?, job_id))?;
        if payload.is_none() {
            return Ok(payload);
        }
        py.import("json")?.call_method1("loads", (payload,))
    }

    fn detail<'py>(&self, token: &Obj<'py>, job_id: &Obj<'py>) -> PyResult<Obj<'py>> {
        let report = self.get(token, job_id)?;
        if report.is_none() {
            return Err(crate::settings::http_error(
                token.py(),
                404,
                Some("没有找到这份归档"),
            ));
        }
        Ok(report)
    }
}
