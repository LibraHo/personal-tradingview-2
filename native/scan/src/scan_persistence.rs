//! Select the SQLite file or caller-owned connection before starting a write.
//! A failed write must never be retried on the other connection.
use crate::{
    history_write::{builtin_adapters, has_adapters},
    python_db::with_connection,
    scan_queue::scan_halt,
    scan_records::{scan_get_record, scan_progress, scan_put_record, scan_write_progress},
};
use pyo3::{
    exceptions::{
        PyAttributeError, PyKeyError, PyOverflowError, PyRecursionError, PyTypeError, PyValueError,
    },
    prelude::*,
    types::{PyBool, PyDict, PyInt, PyString, PyTuple},
    IntoPyObjectExt,
};

type Obj<'py> = Bound<'py, PyAny>;

#[pyclass(frozen)]
pub struct ScanStore {
    host: Py<PyAny>,
}

fn session<'py>(service: &Obj<'py>) -> PyResult<Obj<'py>> {
    service.getattr("job_connection")?.call_method0("get")
}

fn hydrate<'py>(service: &Obj<'py>, id: &Obj<'py>, checkpoint: &Obj<'py>) -> PyResult<Obj<'py>> {
    if checkpoint.is_none() {
        return Err(PyKeyError::new_err(id.clone().unbind()));
    }
    service.call_method("hydrate_job", checkpoint.downcast::<PyTuple>()?, None)
}

fn monitor_id<'py>(job: &Obj<'py>) -> PyResult<Obj<'py>> {
    let monitor = job.call_method1("get", ("monitor_id",))?;
    if monitor.is_truthy()? {
        Ok(monitor)
    } else {
        Ok(job.py().None().into_bound(job.py()))
    }
}

fn compatible(id: &Obj<'_>, monitor: &Obj<'_>) -> bool {
    id.is_exact_instance_of::<PyString>()
        && (monitor.is_none() || monitor.is_exact_instance_of::<PyString>())
}

// A deleted monitor takes precedence over malformed data in a late result.
// On encoding failure defer to the transaction which checks deletion first.
fn encoded<T>(py: Python<'_>, result: PyResult<T>, checkpoint: bool) -> PyResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err)
            if err.is_instance_of::<PyTypeError>(py)
                || err.is_instance_of::<PyValueError>(py)
                || err.is_instance_of::<PyOverflowError>(py)
                || (checkpoint
                    && (err.is_instance_of::<PyKeyError>(py)
                        || err.is_instance_of::<PyAttributeError>(py)
                        || err.is_instance_of::<PyRecursionError>(py))) =>
        {
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

impl ScanStore {
    fn clock<'py>(&self, py: Python<'py>) -> PyResult<Obj<'py>> {
        self.host.bind(py).getattr("time")?.getattr("time")
    }

    // Preserve sqlite3's original decoding errors for damaged legacy rows.
    fn read<'py>(
        &self,
        service: &Obj<'py>,
        method: &str,
        key: &Obj<'py>,
        cutoff: Option<&Obj<'py>>,
    ) -> PyResult<Option<Obj<'py>>> {
        let py = service.py();
        let host = self.host.bind(py);
        let cache = host.getattr("native_cache")?;
        let reader = cache.getattr(method)?;
        if reader.is_none() {
            return Ok(None);
        }
        let path = service.getattr("native_database")?;
        if path.is_none() {
            return Ok(None);
        }
        let error = cache.getattr("database_error")?;
        let conn = session(service)?;
        let value = match cutoff {
            Some(cutoff) => reader.call1((path, key, error, cutoff, conn)),
            None => reader.call1((path, key, error, conn)),
        };
        match value {
            Ok(row) => Ok(Some(row)),
            Err(err)
                if err.is_instance(py, &host.getattr("sqlite3")?.getattr("DatabaseError")?) =>
            {
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }
}

#[pymethods]
impl ScanStore {
    #[new]
    fn new(host: Py<PyAny>) -> Self {
        Self { host }
    }

    fn database<'py>(&self, service: &Obj<'py>, checkpoint: bool) -> PyResult<Option<Obj<'py>>> {
        let py = service.py();
        if checkpoint {
            let cache = self.host.bind(py).getattr("native_cache")?;
            if cache.getattr("save_job_checkpoint")?.is_none()
                || cache.getattr("read_job")?.is_none()
                || builtin_adapters(py)?
            {
                return Ok(None);
            }
        } else if has_adapters(py, [py.get_type::<PyString>()])? {
            return Ok(None);
        }
        let path = service.getattr("database_path")?;
        if path.is_none()
            || service
                .getattr("db")?
                .ne(service.getattr("main")?.getattr("connect_db")?)?
        {
            return Ok(None);
        }
        Ok(Some(path.call0()?))
    }

    fn rows<'py>(
        &self,
        service: &Obj<'py>,
        query: &Obj<'py>,
        cutoff: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        self.read(service, "job_queue_rows", query, Some(cutoff))
    }

    fn get<'py>(&self, service: &Obj<'py>, kind: &str, id: &Obj<'py>) -> PyResult<Obj<'py>> {
        if kind == "jobs" && id.is_exact_instance_of::<PyString>() {
            if let Some(row) = self.read(service, "read_job", id, None)? {
                return hydrate(service, id, &row);
            }
        }
        with_connection(&service.getattr("db")?, |db| scan_get_record(db, kind, id))
    }

    fn halt<'py>(&self, service: &Obj<'py>, job: &Obj<'py>) -> PyResult<bool> {
        let py = service.py();
        let id = job.get_item("id")?;
        let row = if id.is_exact_instance_of::<PyString>() {
            self.read(service, "job_control_state", &id, None)?
        } else {
            None
        };
        scan_halt(
            service,
            job,
            &row.unwrap_or_else(|| py.NotImplemented().into_bound(py)),
            &self.clock(py)?,
        )
    }

    /// Allocate the plan revision under the same reserved lock as the write.
    /// A concurrent browser edit must not overwrite the same version number.
    fn plan<'py>(&self, service: &Obj<'py>, data: &Obj<'py>, id: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = data.py();
        let host = self.host.bind(py);
        host.call_method1("validate_plan", (data,))?;
        let edit = id.is_truthy()?;
        let key = if edit {
            id.clone()
        } else {
            host.call_method0("uid")?
        };
        let plan = PyDict::new(py);
        plan.call_method1("update", (data,))?;
        plan.set_item("id", &key)?;
        let clock = self.clock(py)?;
        let dump = host.getattr("dump")?;
        with_connection(&service.getattr("db")?, |db| {
            if !db.getattr("in_transaction")?.is_truthy()? {
                db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            }
            let version = if edit {
                scan_get_record(db, "plans", &key)?
                    .get_item("version")?
                    .add(1)?
            } else {
                1.into_bound_py_any(py)?
            };
            plan.set_item("version", version)?;
            plan.set_item("updated", clock.call0()?)?;
            scan_put_record(db, "plans", plan.as_any(), &clock, &dump)
        })
    }

    fn put<'py>(&self, service: &Obj<'py>, kind: &str, value: &Obj<'py>) -> PyResult<Obj<'py>> {
        let py = service.py();
        let clock = self.clock(py)?;
        value.set_item("updated", clock.call0()?)?;
        let host = self.host.bind(py);
        let dump = host.getattr("dump")?;
        if kind == "jobs" {
            let path = service.getattr("job_store_path")?;
            let monitor = monitor_id(value)?;
            let id = value.call_method1("get", ("id",))?;
            if !path.is_none() && compatible(&id, &monitor) {
                if let Some(payload) = encoded(py, dump.call1((value,)), true)? {
                    let cache = host.getattr("native_cache")?;
                    let result = cache.call_method1(
                        "save_job_checkpoint",
                        (
                            path,
                            &id,
                            monitor,
                            payload,
                            value.get_item("updated")?,
                            cache.getattr("database_error")?,
                            session(service)?,
                        ),
                    )?;
                    if result.is(&PyBool::new(py, true)) {
                        return Ok(value.clone());
                    }
                    if !result.is(&py.NotImplemented()) {
                        return hydrate(service, &id, &result);
                    }
                }
            }
        }
        with_connection(&service.getattr("db")?, |db| {
            scan_put_record(db, kind, value, &clock, &dump)
        })
    }

    fn save_progress<'py>(
        &self,
        service: &Obj<'py>,
        job: &Obj<'py>,
        result: &Obj<'py>,
    ) -> PyResult<()> {
        let py = service.py();
        let progress = scan_progress(job, &self.clock(py)?)?;
        let host = self.host.bind(py);
        let dump = host.getattr("dump")?;
        let cache = host.getattr("native_cache")?;
        let save = cache.getattr("save_job_progress")?;
        let path = if save.is_none() {
            py.None().into_bound(py)
        } else {
            service.getattr("native_database")?
        };
        let monitor = monitor_id(job)?;
        if !path.is_none() {
            let id = job.get_item("id")?;
            let done = job.get_item("done")?;
            if compatible(&id, &monitor)
                && done.is_exact_instance_of::<PyInt>()
                && done.extract::<i64>().is_ok()
                && !has_adapters(py, [py.get_type::<PyInt>()])?
            {
                let encode = || -> PyResult<_> {
                    let row = if result.is_none() {
                        py.None().into_bound(py)
                    } else {
                        (done, dump.call1((result,))?).into_bound_py_any(py)?
                    };
                    Ok((row, dump.call1((&progress,))?))
                };
                if let Some((row, summary)) = encoded(py, encode(), false)? {
                    save.call1((
                        path,
                        id,
                        monitor,
                        summary,
                        row,
                        cache.getattr("database_error")?,
                        session(service)?,
                    ))?;
                    return Ok(());
                }
            }
        }
        with_connection(&service.getattr("db")?, |db| {
            scan_write_progress(db, job, result, progress.as_any(), &dump)
        })
    }
}
