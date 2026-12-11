use crate::{history::bind_sqlite, history_write::sqlite_error, job_store::cell};
use nas_market_storage::trade_log as store;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};
use std::path::PathBuf;

#[pyclass(frozen)]
pub struct TradeLog {
    path: PathBuf,
    database_error: Py<PyAny>,
}

impl TradeLog {
    fn read<'py>(
        &self,
        py: Python<'py>,
        id: Option<&str>,
        scope: Option<(&str, &str)>,
    ) -> PyResult<Bound<'py, PyList>> {
        let data = py
            .allow_threads(|| store::read(&self.path, id))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))?;
        let decode = py.import("json")?.getattr("loads")?;
        let out = PyList::empty(py);
        for values in data.rows {
            let record = PyDict::new(py);
            for (name, value) in data.names.iter().zip(values) {
                record.set_item(name, cell(py, value)?)?;
            }
            let payload = decode.call1((record.as_any().get_item("payload")?,))?;
            let result = record.as_any().get_item("result")?;
            if result.is_truthy()? {
                record.set_item("result", decode.call1((result,))?)?;
            } else {
                record.set_item("result", py.None())?;
            }
            if let Some((acc, env)) = scope {
                if !payload.get_item("acc_id")?.eq(acc)? || !payload.get_item("env")?.eq(env)? {
                    continue;
                }
            }
            record.set_item("payload", payload)?;
            out.append(record)?;
        }
        Ok(out)
    }
}

#[pymethods]
impl TradeLog {
    #[new]
    fn new(py: Python<'_>, path: PathBuf, database_error: Py<PyAny>) -> PyResult<Self> {
        bind_sqlite(py)?;
        Ok(Self {
            path,
            database_error,
        })
    }

    fn operation<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
        Ok(self.read(py, Some(id), None)?.iter().next())
    }

    fn journal<'py>(&self, py: Python<'py>, acc: &str, env: &str) -> PyResult<Bound<'py, PyList>> {
        self.read(py, None, Some((acc, env)))
    }
}
