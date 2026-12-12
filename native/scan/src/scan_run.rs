//! Manage one scan across lock acquisition, provider I/O, and cancellation.
//! The host owns the asyncio lock and waits in the same task as the SQLite session.
use crate::{
    scan_batch::{scan_job_abort, scan_job_start},
    scan_execution::scan_execute,
    scan_io::ScanRequest,
};
use pyo3::{exceptions::PyException, prelude::*};

type Obj<'py> = Bound<'py, PyAny>;

#[pyclass]
pub struct ScanRun {
    service: Py<PyAny>,
    host: Py<PyAny>,
    job: Py<PyAny>,
    monitor: Py<PyAny>,
    token: Option<Py<PyAny>>,
}

impl ScanRun {
    fn clock<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        self.host.bind(py).getattr("time")?.getattr("time")
    }

    fn outcome(&self, error: &Obj<'_>) -> PyResult<bool> {
        if error.is_none() {
            return Ok(false);
        }
        let py = error.py();
        let cancelled = error.is_instance(
            &self
                .host
                .bind(py)
                .getattr("asyncio")?
                .getattr("CancelledError")?,
        )?;
        if !cancelled && !error.is_instance_of::<PyException>() {
            return Ok(false);
        }
        scan_job_abort(
            self.service.bind(py),
            self.job.bind(py),
            cancelled,
            error,
            &self.clock(py)?,
        )?;
        // A cancelled task must still propagate cancellation to asyncio.
        Ok(!cancelled)
    }

    fn cleanup(&mut self, py: Python<'_>) -> PyResult<()> {
        let service = self.service.bind(py);
        if let Some(token) = self.token.take() {
            let context = service.getattr("job_connection")?;
            let closed = context
                .call_method0("get")
                .and_then(|s| s.call_method0("close"));
            context.call_method1("reset", (token,))?;
            closed?;
        }
        if self.monitor.bind(py).is_truthy()? {
            let id = self.job.bind(py).get_item("id")?;
            let latest = service.call_method1("get", ("jobs", id))?;
            service.call_method1("finish_monitor", (latest,))?;
        }
        Ok(())
    }
}

#[pymethods]
impl ScanRun {
    #[new]
    fn new(service: Py<PyAny>, host: Py<PyAny>, job: Py<PyAny>, monitor: Py<PyAny>) -> Self {
        Self {
            service,
            host,
            job,
            monitor,
            token: None,
        }
    }

    fn __enter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn start(&mut self, targets: &Obj<'_>) -> PyResult<Option<ScanRequest>> {
        let py = targets.py();
        let service = self.service.bind(py);
        let factory = self
            .host
            .bind(py)
            .getattr("native_cache")?
            .getattr("job_session")?;
        if !factory.is_none() && !service.getattr("native_database")?.is_none() {
            self.token = Some(
                service
                    .getattr("job_connection")?
                    .call_method1("set", (factory.call0()?,))?
                    .unbind(),
            );
        }
        let job = self.job.bind(py);
        if service
            .call_method1("halt_requested", (job,))?
            .is_truthy()?
        {
            return Ok(None);
        }
        self.job = scan_job_start(service, &job.get_item("id")?, &self.clock(py)?)?.unbind();
        scan_execute(
            self.service.clone_ref(py),
            self.host.clone_ref(py),
            self.job.bind(py),
            self.monitor.bind(py),
            targets,
        )
        .map(Some)
    }

    fn __exit__(&mut self, _kind: &Obj<'_>, error: &Obj<'_>, _trace: &Obj<'_>) -> PyResult<bool> {
        let result = self.outcome(error);
        self.cleanup(error.py())?;
        result
    }
}
