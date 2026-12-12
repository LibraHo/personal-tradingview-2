//! Own scan task registration, slow-phase reporting and shutdown policy.
//! Await on the host loop so provider contexts, locks and cancellation are shared.
use crate::{
    market_routes::attr,
    monitor_edits::scan_monitor_delete,
    python_db::with_connection,
    scan_io::ScanRequest,
    scan_queue::{scan_control, scan_runner},
    scan_restart::scan_restart,
    scan_submission::scan_retry_request,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<ScanPhase>()?;
    module.add_function(wrap_pyfunction!(scan_live_identity, module)?)?;
    module.add_function(wrap_pyfunction!(scan_retry_submit, module)?)?;
    module.add_function(wrap_pyfunction!(scan_control_and_drain, module)?)?;
    module.add_function(wrap_pyfunction!(scan_launch, module)?)?;
    module.add_function(wrap_pyfunction!(scan_enqueue, module)?)?;
    module.add_function(wrap_pyfunction!(scan_start, module)?)?;
    module.add_function(wrap_pyfunction!(scan_shutdown, module)?)?;
    module.add_function(wrap_pyfunction!(scan_delete_and_drain, module)?)?;
    Ok(())
}

#[pyclass]
struct ScanPhase {
    job: Py<PyAny>,
    save: Py<PyAny>,
    fields: Py<PyDict>,
    clock: Py<PyAny>,
    timer: Option<Py<PyAny>>,
}
#[pymethods]
impl ScanPhase {
    #[new]
    fn new(
        service: &Obj<'_>,
        job: Py<PyAny>,
        phase: &Obj<'_>,
        symbol: &Obj<'_>,
        period: &Obj<'_>,
        clock: Py<PyAny>,
    ) -> PyResult<Self> {
        let fields = PyDict::new(service.py());
        fields.set_item("phase", phase)?;
        fields.set_item("current_symbol", symbol)?;
        fields.set_item("current_period", period)?;
        Ok(Self {
            job,
            save: service.getattr("save_progress")?.unbind(),
            fields: fields.unbind(),
            clock,
            timer: None,
        })
    }

    fn __enter__(&mut self, py: Python<'_>) -> PyResult<()> {
        // Fast operations publish when the result commits. Only publish an
        // interim checkpoint if the operation is still in flight after 250ms.
        let fields = self.fields.bind(py);
        fields.set_item("phase_started_at", self.clock.call0(py)?)?;
        self.job.call_method1(py, "update", (fields,))?;
        self.timer = Some(
            py.import("asyncio")?
                .call_method0("get_running_loop")?
                .call_method1("call_later", (0.25, self.save.bind(py), self.job.bind(py)))?
                .unbind(),
        );
        Ok(())
    }
    fn __exit__(
        &mut self,
        py: Python<'_>,
        _kind: &Obj<'_>,
        _error: &Obj<'_>,
        _trace: &Obj<'_>,
    ) -> PyResult<()> {
        if let Some(timer) = self.timer.take() {
            timer.call_method0(py, "cancel")?;
        }
        Ok(())
    }
}

#[pyfunction]
fn scan_launch<'py>(service: &Obj<'py>, work: &Obj<'py>) -> PyResult<Obj<'py>> {
    let task = service
        .py()
        .import("asyncio")?
        .call_method1("create_task", (work,))?;
    let tasks = service.getattr("tasks")?;
    tasks.call_method1("add", (&task,))?;
    task.call_method1("add_done_callback", (tasks.getattr("discard")?,))?;
    Ok(task)
}

#[pyclass(frozen)]
struct Finished {
    runners: Py<PyAny>,
    id: Py<PyAny>,
}
#[pymethods]
impl Finished {
    fn __call__(&self, completed: &Obj<'_>) -> PyResult<()> {
        let py = completed.py();
        let runners = self.runners.bind(py);
        let id = self.id.bind(py);
        // A resume may already have registered a new runner under the same ID.
        if runners.call_method1("get", (id,))?.is(completed) {
            runners.del_item(id)?;
        }
        Ok(())
    }
}

#[pyfunction]
fn scan_enqueue<'py>(service: &Obj<'py>, id: &Obj<'py>, monitor: &Obj<'py>) -> PyResult<()> {
    if let Some(task) = scan_runner(service, id, monitor)? {
        let finished = Finished {
            runners: service.getattr("runners")?.unbind(),
            id: id.clone().unbind(),
        };
        task.call_method1("add_done_callback", (Py::new(service.py(), finished)?,))?;
    }
    Ok(())
}

#[pyfunction]
fn scan_start(service: &Obj<'_>, clock: &Obj<'_>) -> PyResult<()> {
    service.call_method0("init")?;
    scan_restart(service, clock)?;
    let task = service
        .py()
        .import("asyncio")?
        .call_method1("create_task", (service.call_method0("schedule")?,))?;
    service.setattr("worker", task)
}

fn drain<'py>(tasks: &Bound<'py, PyList>) -> PyResult<Option<Py<PyAny>>> {
    if tasks.is_empty() {
        return Ok(None);
    }
    for task in tasks.iter() {
        task.call_method0("cancel")?;
    }
    let py = tasks.py();
    Ok(Some(gather(PyTuple::new(py, tasks.iter())?)?))
}

fn gather(args: Bound<'_, PyTuple>) -> PyResult<Py<PyAny>> {
    let py = args.py();
    let opts = PyDict::new(py);
    opts.set_item("return_exceptions", true)?;
    Ok(py
        .import("asyncio")?
        .call_method("gather", args, Some(&opts))?
        .unbind())
}

/// Unlike the startup manifest, the job fingerprint must see changes to
/// arbitrary routed or embedded providers at execution and recovery time.
#[pyfunction]
fn scan_live_identity<'py>(main: &Obj<'py>) -> PyResult<Obj<'py>> {
    let py = main.py();
    let Some(feed) = attr(main, "market_data")?.filter(|v| !v.is_none()) else {
        return Ok(PyString::new(py, "").into_any());
    };
    if let Some(identity) = attr(&feed, "identity")? {
        return Ok(identity);
    }
    let source = feed.getattr("provider")?.getattr("source_id")?;
    let adjustment = feed.getattr("adjustment")?;
    Ok(PyString::new(py, &format!("{source}/{adjustment}")).into_any())
}

#[pyfunction]
fn scan_retry_submit<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    source: &Obj<'py>,
    host: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let (parent, monitor) = scan_retry_request(service, id, host)?;
    let options = PyDict::new(service.py());
    options.set_item("monitor", monitor)?;
    options.set_item("source", source)?;
    options.set_item("force", true)?;
    options.set_item("parent", &parent)?;
    // Re-enter the ordinary submission path so concurrent retries still share
    // the same durable claim. Use the frozen plan, not its latest revision.
    service.call_method("submit", (parent.get_item("plan")?,), Some(&options))
}

#[pyfunction]
fn scan_control_and_drain(
    service: Py<PyAny>,
    id: Py<PyAny>,
    action: Py<PyAny>,
    host: Py<PyAny>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let (view, pending) = Python::with_gil(|py| -> PyResult<_> {
            let service = service.bind(py);
            let id = id.bind(py);
            let host = host.bind(py);
            let path = if id.is_exact_instance_of::<PyString>() {
                service.getattr("job_store_path")?.extract()?
            } else {
                None
            };
            let (value, task) = scan_control(
                service,
                id,
                action.bind(py),
                &host.getattr("time")?.getattr("time")?,
                &host.getattr("JobConflict")?,
                path,
                Some(&host.getattr("native_cache")?.getattr("database_error")?),
            )?;
            // scan_control already cancelled a paused/cancelled runner. A
            // second cancel could interrupt its cleanup and lose a checkpoint.
            let pending = if let Some(task) = task {
                Some(gather(PyTuple::new(py, [task])?)?)
            } else {
                None
            };
            Ok((value.unbind(), pending))
        })?;
        if let Some(pending) = pending {
            io.wait(pending).await?;
        }
        Python::with_gil(|py| service.call_method1(py, "job_view", (view,)))
    })
}

#[pyfunction]
fn scan_shutdown(service: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let pending = Python::with_gil(|py| {
            let service = service.bind(py);
            let tasks = PyList::empty(py);
            let worker = service.getattr("worker")?;
            if worker.is_truthy()? {
                tasks.append(worker)?;
            }
            for task in service.getattr("tasks")?.try_iter()? {
                tasks.append(task?)?;
            }
            drain(&tasks)
        })?;
        if let Some(pending) = pending {
            io.wait(pending).await?;
        }
        Ok(Python::with_gil(|py| py.None()))
    })
}

#[pyfunction]
fn scan_delete_and_drain(service: Py<PyAny>, id: Py<PyAny>, host: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let pending = Python::with_gil(|py| {
            let service = service.bind(py);
            let host = host.bind(py);
            let id = id.bind(py);
            let now = host.getattr("time")?.call_method0("time")?;
            // Persist the tombstone before cancelling providers. A late result
            // must see the deleted monitor even while its runner is unwinding.
            let jobs = with_connection(&service.getattr("db")?, |db| {
                let path = if id.is_exact_instance_of::<PyString>() {
                    host.call_method1("storage_path", (db, service.getattr("job_store_path")?))?
                        .extract()?
                } else {
                    None
                };
                scan_monitor_delete(
                    db,
                    service,
                    id,
                    &now,
                    &host.getattr("dump")?,
                    &host.getattr("set_monitor_routes")?,
                    path,
                    Some(&host.getattr("native_cache")?.getattr("database_error")?),
                )
            })?;
            let runners = service.getattr("runners")?;
            let tasks = PyList::empty(py);
            for key in jobs.iter() {
                if runners.contains(&key)? {
                    tasks.append(runners.get_item(key)?)?;
                }
            }
            drain(&tasks)
        })?;
        if let Some(pending) = pending {
            io.wait(pending).await?;
        }
        Python::with_gil(|py| {
            let out = PyDict::new(py);
            out.set_item("deleted", true)?;
            out.set_item("id", id)?;
            Ok(out.into_any().unbind())
        })
    })
}
