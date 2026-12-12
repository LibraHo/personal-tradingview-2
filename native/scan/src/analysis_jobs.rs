//! Per-application analysis results, retained for polling behind reverse proxies.
use pyo3::{prelude::*, types::PyDict};
use std::collections::VecDeque;

struct Entry {
    id: String,
    result: Option<(f64, Py<PyDict>)>,
}

#[pyclass]
#[derive(Default)]
pub struct AnalysisRegistry {
    entries: VecDeque<Entry>,
}

#[pymethods]
impl AnalysisRegistry {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn reserve(&mut self, id: String, now: f64) -> bool {
        self.entries.retain(|job| {
            job.result
                .as_ref()
                .is_none_or(|(expires, _)| *expires > now)
        });
        if self.entries.iter().filter(|j| j.result.is_none()).count() >= 2 {
            return false;
        }
        if self.entries.len() >= 64 {
            if let Some(oldest) = self.entries.iter().position(|j| j.result.is_some()) {
                self.entries.remove(oldest);
            }
        }
        self.entries.push_back(Entry { id, result: None });
        true
    }

    fn discard(&mut self, id: &str) {
        self.entries.retain(|j| j.id != id);
    }

    fn finish(&mut self, id: &str, now: f64, result: Py<PyDict>) {
        if let Some(job) = self.entries.iter_mut().find(|j| j.id == id) {
            job.result = Some((now + 600.0, result));
        }
    }

    fn read<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        now: f64,
    ) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(job) = self.entries.iter().find(|j| j.id == id) else {
            return Ok(None);
        };
        match &job.result {
            None => {
                let dict = PyDict::new(py);
                dict.set_item("state", "running")?;
                Ok(Some(dict))
            }
            Some((expires, result)) if *expires > now => Ok(Some(result.bind(py).copy()?)),
            _ => Ok(None),
        }
    }
}

#[pyfunction]
pub fn analysis_submit<'py>(
    jobs: &Bound<'py, PyAny>,
    host: &Bound<'py, PyAny>,
    analyze: &Bound<'py, PyAny>,
    body: &Bound<'py, PyAny>,
    on_done: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = jobs.py();
    crate::python_db::with_manager(&jobs.getattr("lock")?, |_| {
        let key = host
            .getattr("secrets")?
            .call_method1("token_urlsafe", (24,))?;
        let registry = jobs.getattr("registry")?;
        if !registry
            .call_method1("reserve", (&key, host.call_method0("monotonic")?))?
            .is_truthy()?
        {
            return Err(PyErr::from_value(host.call_method1(
                "HTTPException",
                (429, "已有两个分析正在进行，请稍后再试"),
            )?));
        }
        if let Err(err) = jobs.getattr("executor")?.call_method1(
            "submit",
            (jobs.getattr("_run")?, &key, analyze, body, on_done),
        ) {
            if err.is_instance_of::<pyo3::exceptions::PyException>(py) {
                registry.call_method1("discard", (&key,))?;
            }
            return Err(err);
        }
        let result = PyDict::new(py);
        result.set_item("id", key)?;
        Ok(result)
    })
}

#[pyfunction]
pub fn analysis_run<'py>(
    jobs: &Bound<'py, PyAny>,
    host: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
    analyze: &Bound<'py, PyAny>,
    body: &Bound<'py, PyAny>,
    on_done: &Bound<'py, PyAny>,
) -> PyResult<()> {
    let py = jobs.py();
    let action = || -> PyResult<Bound<'py, PyAny>> {
        let report = analyze.call1((body,))?;
        if on_done.is_truthy()? {
            on_done.call1((key, report))
        } else {
            Ok(report)
        }
    };
    let result = PyDict::new(py);
    match action() {
        Ok(report) => {
            result.set_item("state", "done")?;
            result.set_item("result", report)?;
        }
        Err(err) => {
            result.set_item("state", "failed")?;
            if err.value(py).is_instance(&host.getattr("HTTPException")?)? {
                result.set_item("message", err.value(py).getattr("detail")?.str()?)?;
            } else if err.is_instance_of::<pyo3::exceptions::PyException>(py) {
                // Preserve exception details in the server log only.
                let kwargs = PyDict::new(py);
                kwargs.set_item(
                    "exc_info",
                    (err.get_type(py), err.value(py), err.traceback(py)),
                )?;
                host.getattr("logging")?
                    .call_method1("getLogger", (host.getattr("__name__")?,))?
                    .call_method("exception", ("Market analysis failed",), Some(&kwargs))?;
                result.set_item("message", "分析服务暂时不可用，请重试")?;
            } else {
                return Err(err);
            }
        }
    }
    crate::python_db::with_manager(&jobs.getattr("lock")?, |_| {
        jobs.getattr("registry")?
            .call_method1("finish", (key, host.call_method0("monotonic")?, result))?;
        Ok(())
    })
}

#[pyfunction]
pub fn analysis_poll<'py>(
    jobs: &Bound<'py, PyAny>,
    host: &Bound<'py, PyAny>,
    key: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let py = jobs.py();
    let result = crate::python_db::with_manager(&jobs.getattr("lock")?, |_| {
        jobs.getattr("registry")?
            .call_method1("read", (key, host.call_method0("monotonic")?))
    })?;
    if result.is_none() {
        return Err(PyErr::from_value(host.call_method1(
            "HTTPException",
            (404, "本次分析已过期，请重新分析"),
        )?));
    }
    let headers = PyDict::new(py);
    headers.set_item("Cache-Control", "no-store")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("headers", headers)?;
    host.call_method("JSONResponse", (result,), Some(&kwargs))
}
