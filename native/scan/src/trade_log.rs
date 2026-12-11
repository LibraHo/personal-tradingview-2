use crate::{history::bind_sqlite, history_write::sqlite_error, job_store::cell};
use nas_market_storage::trade_log as store;
use pyo3::{
    exceptions::PyValueError,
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

    fn initialize(&self, py: Python<'_>, source: &str) -> PyResult<()> {
        let mismatch = py
            .allow_threads(|| store::initialize(&self.path, source))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))?;
        match mismatch {
            Some(message) => Err(PyValueError::new_err(message)),
            None => Ok(()),
        }
    }

    fn pending<'py>(&self, py: Python<'py>) -> PyResult<Vec<Py<PyAny>>> {
        let rows = py
            .allow_threads(|| store::pending_payloads(&self.path))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))?;
        rows.into_iter().map(|v| cell(py, v)).collect()
    }

    #[pyo3(signature=(id,owner,kind,payload,created,check,protection=None))]
    fn reserve(
        &self,
        py: Python<'_>,
        id: &str,
        owner: &str,
        kind: &str,
        payload: &str,
        created: f64,
        check: Py<PyAny>,
        protection: Option<&str>,
    ) -> PyResult<bool> {
        let op = store::Reservation {
            id,
            owner,
            kind,
            payload,
            created,
            protection,
        };
        py.allow_threads(|| {
            store::reserve(&self.path, op, |rows| {
                if rows.is_empty() {
                    return Ok(());
                }
                Python::with_gil(|py| {
                    let payloads = rows
                        .into_iter()
                        .map(|v| cell(py, v))
                        .collect::<PyResult<Vec<_>>>()?;
                    check.call1(py, (payloads,))?;
                    Ok(())
                })
            })
        })
        .map_err(|e| sqlite_error(self.database_error.bind(py), e))?
    }

    #[pyo3(signature=(id,state,result=None))]
    fn settle(&self, py: Python<'_>, id: &str, state: &str, result: Option<&str>) -> PyResult<()> {
        py.allow_threads(|| store::settle(&self.path, id, state, result))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))
    }

    fn recover_plans(&self, py: Python<'_>) -> PyResult<()> {
        let json = py.import("json")?;
        let loads = json.getattr("loads")?.unbind();
        let dumps = json.getattr("dumps")?.unbind();
        py.allow_threads(|| {
            store::recover_plans(&self.path, |raw| {
                Python::with_gil(|py| {
                    let plan = loads.call1(py, (cell(py, raw)?,))?;
                    let plan = plan.bind(py);
                    if !plan.get_item("state")?.eq("WAITING")? {
                        return Ok(None);
                    }
                    plan.set_item("state", "PAUSED")?;
                    plan.set_item("message", "服务已重启，请核对买单和止损后重新启用跟进")?;
                    Ok(Some(dumps.call1(py, (plan,))?.extract(py)?))
                })
            })
        })
        .map_err(|e| sqlite_error(self.database_error.bind(py), e))?
    }

    #[pyo3(signature=(acc,env))]
    fn plans<'py>(
        &self,
        py: Python<'py>,
        acc: Option<&str>,
        env: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let rows = py
            .allow_threads(|| store::plans(&self.path))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))?;
        let loads = py.import("json")?.getattr("loads")?;
        let plans = PyList::empty(py);
        for row in rows {
            let plan = loads.call1((cell(py, row)?,))?;
            if !plan.is_truthy()? {
                continue;
            }
            if let Some(acc) = acc {
                if !plan.get_item("acc_id")?.eq(acc)? || !plan.get_item("env")?.eq(env)? {
                    continue;
                }
            }
            plans.append(plan)?;
        }
        Ok(plans)
    }

    fn save_plan(&self, py: Python<'_>, id: &str, data: &str) -> PyResult<()> {
        py.allow_threads(|| store::save_plan(&self.path, id, data))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))
    }

    #[pyo3(signature=(data=None))]
    fn presets(&self, py: Python<'_>, data: Option<&str>) -> PyResult<Vec<Py<PyAny>>> {
        let row = py
            .allow_threads(|| store::presets(&self.path, data))
            .map_err(|e| sqlite_error(self.database_error.bind(py), e))?;
        row.into_iter().map(|v| cell(py, v)).collect()
    }

    fn operation<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
        Ok(self.read(py, Some(id), None)?.iter().next())
    }

    fn journal<'py>(&self, py: Python<'py>, acc: &str, env: &str) -> PyResult<Bound<'py, PyList>> {
        self.read(py, None, Some((acc, env)))
    }
}
