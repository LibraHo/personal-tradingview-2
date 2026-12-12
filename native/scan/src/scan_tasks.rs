//! Own scan task registration, slow-phase reporting and shutdown policy.
//! Await on the host loop so provider contexts, locks and cancellation are shared.
use crate::{
    monitor_edits::scan_monitor_delete, python_db::with_connection, scan_io::ScanRequest,
    scan_queue::scan_runner, scan_restart::scan_restart,
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString, PyTuple},
};
type Obj<'py> = Bound<'py, PyAny>;

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<ScanPhase>()?;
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
    let py = tasks.py();
    for task in tasks.iter() {
        task.call_method0("cancel")?;
    }
    let args = PyTuple::new(py, tasks.iter())?;
    let opts = PyDict::new(py);
    opts.set_item("return_exceptions", true)?;
    Ok(Some(
        py.import("asyncio")?
            .call_method("gather", args, Some(&opts))?
            .unbind(),
    ))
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
