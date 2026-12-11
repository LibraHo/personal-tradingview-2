use crate::{
    history::bind_sqlite,
    history_write::{sqlite_error, value},
};
use nas_market_history::{Error, Value};
use nas_market_storage::strategies::{self as store, Event};
use pyo3::{exceptions::PyTypeError, prelude::*};
use std::path::PathBuf;

#[pyclass(frozen)]
pub struct StrategyDatabase {
    path: PathBuf,
    database_error: Py<PyAny>,
}

impl StrategyDatabase {
    fn run<T: Send>(
        &self,
        py: Python<'_>,
        action: impl FnOnce(&std::path::Path) -> Result<T, Error> + Send,
    ) -> PyResult<T> {
        py.allow_threads(|| action(&self.path))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))
    }
}

fn scalar(v: &Bound<'_, PyAny>) -> PyResult<Value> {
    value(v).ok_or_else(|| PyTypeError::new_err("unsupported SQLite strategy parameter"))
}

#[pymethods]
impl StrategyDatabase {
    #[new]
    fn new(py: Python<'_>, path: PathBuf, database_error: Py<PyAny>) -> PyResult<Self> {
        bind_sqlite(py)?;
        let db = Self {
            path,
            database_error,
        };
        db.run(py, |path| store::init(&store::open(path)?))?;
        Ok(db)
    }

    #[pyo3(signature=(kind,id=None))]
    fn records<'py>(
        &self,
        py: Python<'py>,
        kind: &str,
        id: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        use pyo3::types::{PyDict, PyList};
        let query = match (kind, id) {
            ("ids", None) => store::Query::Ids,
            ("get", Some(id)) => store::Query::Get(id),
            ("events", Some(id)) => store::Query::Events(id),
            _ => return Err(PyTypeError::new_err("unknown strategy query")),
        };
        let found = py.allow_threads(|| store::records(&store::open(&self.path)?, query));
        let records = match found {
            Ok(rows) => rows,
            // sqlite3 reports the original undecodable column and byte sequence.
            Err(Error::FromSqlConversionFailure(..)) => {
                return Ok(py.NotImplemented().into_bound(py))
            }
            Err(e) => return Err(sqlite_error(self.database_error.bind(py), e)),
        };
        let out = PyList::empty(py);
        for values in records.rows {
            let item = PyDict::new(py);
            for (name, value) in records.columns.iter().zip(values) {
                item.set_item(name, crate::job_store::cell(py, value)?)?;
            }
            out.append(item)?;
        }
        Ok(out.into_any())
    }

    fn save(
        &self,
        py: Python<'_>,
        id: &str,
        config: &str,
        updated: &Bound<'_, PyAny>,
        new: bool,
    ) -> PyResult<bool> {
        let updated = scalar(updated)?;
        self.run(py, |path| {
            store::save(&mut store::open(path)?, id, config, &updated, new)
        })
    }

    fn start(
        &self,
        py: Python<'_>,
        id: &str,
        enabled: i64,
        baseline: &Bound<'_, PyAny>,
        updated: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let baseline = scalar(baseline)?;
        let updated = scalar(updated)?;
        self.run(py, |path| {
            store::start(&mut store::open(path)?, id, enabled, &baseline, &updated)
        })
    }

    fn delete(&self, py: Python<'_>, id: &str) -> PyResult<()> {
        self.run(py, |path| store::delete(&mut store::open(path)?, id))
    }

    fn event(
        &self,
        py: Python<'_>,
        id: &str,
        created: &Bound<'_, PyAny>,
        kind: &str,
        message: &str,
        detail: &str,
    ) -> PyResult<()> {
        let created = scalar(created)?;
        self.run(py, |path| {
            store::event(
                &mut store::open(path)?,
                id,
                Event {
                    created: &created,
                    kind,
                    message,
                    detail,
                },
            )
        })
    }

    #[pyo3(signature=(id,bar,revision,missed))]
    fn claim(
        &self,
        py: Python<'_>,
        id: &str,
        bar: &Bound<'_, PyAny>,
        revision: Option<&Bound<'_, PyAny>>,
        missed: Option<(Bound<'_, PyAny>, String)>,
    ) -> PyResult<bool> {
        let bar = scalar(bar)?;
        let revision = revision.map(scalar).transpose()?;
        let missed = missed
            .map(|(t, s)| scalar(&t).map(|t| (t, s)))
            .transpose()?;
        self.run(py, |path| {
            store::claim(
                &mut store::open(path)?,
                id,
                &bar,
                revision.as_ref(),
                missed.as_ref().map(|(created, detail)| Event {
                    created,
                    kind: "SKIPPED",
                    message: "已跳过断线期间的历史信号，不补单",
                    detail,
                }),
            )
        })
    }
}
