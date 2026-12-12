//! Dispatch and lifecycle decisions. The host owns the asyncio event loop.
use crate::{
    job_store::job_command, monitor_settings::validity_status, python_db::with_connection,
    scan_audit::scan_job_view,
};
use nas_market_storage::{
    jobs,
    scan_checkpoint::{self, Decision},
    with_job_connection,
};
use pyo3::{
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyList, PyString},
};
use std::path::PathBuf;

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn scan_visible_job<'py>(
    service: &Obj<'py>,
    job: &Obj<'py>,
    reused: &Obj<'py>,
    reason: &Obj<'py>,
    positions: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let job = if job.is_instance_of::<PyString>() {
        service.call_method1("get", ("jobs", job))?
    } else if job.is_instance_of::<PyDict>() {
        job.clone()
    } else {
        job.py().import("builtins")?.call_method1("dict", (job,))?
    };
    let view = scan_job_view(job.downcast()?, reused, reason, clock)?;
    if view.as_any().get_item("status")?.eq("queued")? {
        let id = view.as_any().get_item("id")?;
        if !positions.is_none() {
            view.set_item("queue_position", positions.call_method1("get", (id,))?)?;
        } else {
            let mut rows = service.call_method1("native_queue_rows", ("positions",))?;
            if rows.is_none() {
                rows = with_connection(&service.getattr("db")?, |db| {
                    db.call_method1("execute", (jobs::QUEUED_IDS,))?
                        .call_method0("fetchall")
                })?;
            }
            let mut position = None;
            for (i, row) in rows.try_iter()?.enumerate() {
                if row?.get_item(0)?.eq(&id)? {
                    position = Some(i + 1);
                    break;
                }
            }
            view.set_item("queue_position", position)?;
        }
    }
    Ok(view)
}

fn active(task: &Obj<'_>) -> PyResult<bool> {
    Ok(task.is_truthy()? && !task.call_method0("done")?.is_truthy()?)
}

#[pyfunction]
pub fn scan_runner<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    monitor: &Obj<'py>,
) -> PyResult<Option<Obj<'py>>> {
    let runners = service.getattr("runners")?;
    if active(&runners.call_method1("get", (id,))?)? {
        return Ok(None);
    }
    let job = service.call_method1("get", ("jobs", id))?;
    let snapshot = job.call_method1("get", ("monitor_snapshot",))?;
    let selected = if snapshot.is_truthy()? {
        &snapshot
    } else {
        monitor
    };
    let work = service.call_method1("execute", (job, service.py().None(), selected))?;
    let task = service.call_method1("launch", (work,))?;
    runners.set_item(id, &task)?;
    Ok(Some(task))
}

/// The returned task, when present, must drain before the host reloads the job.
#[pyfunction]
#[pyo3(signature=(service,id,action,clock,conflict,database=None,database_error=None))]
pub fn scan_control<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    action: &Obj<'py>,
    clock: &Obj<'py>,
    conflict: &Obj<'py>,
    database: Option<PathBuf>,
    database_error: Option<&Obj<'py>>,
) -> PyResult<(Obj<'py>, Option<Obj<'py>>)> {
    let py = service.py();
    let command = action.extract::<String>().unwrap_or_default();
    let valid = matches!(command.as_str(), "pause" | "resume" | "cancel");
    let now = clock.call0()?;
    if let (true, Some(path), Some(factory), Ok(key), Ok(stamp)) = (
        valid,
        database,
        database_error,
        id.extract::<String>(),
        now.extract::<f64>(),
    ) {
        crate::history::bind_sqlite(py)?;
        let outcome = py
            .allow_threads(|| {
                with_job_connection(&path, None, |db| {
                    scan_checkpoint::control(db, &key, &command, stamp)
                })
            })
            .map_err(|e| crate::history_write::sqlite_error(factory, e))?;
        match outcome {
            Decision::Missing => return Err(PyKeyError::new_err(key)),
            Decision::Conflict(message) => {
                return Err(PyErr::from_value(conflict.call1((message,))?))
            }
            Decision::Unchanged => return Ok((id.clone(), None)),
            Decision::Changed { state, monitor } => {
                let monitor = monitor.into_pyobject(py)?;
                return apply_control(service, id, state, monitor.as_any(), None);
            }
            Decision::Unsupported => {}
        }
    }
    let job = service.call_method1("get", ("jobs", id))?;
    let state = job.get_item("status")?;
    if !valid {
        return Err(PyValueError::new_err("操作须为 pause、resume 或 cancel"));
    }
    let monitor_id = job.call_method1("get", ("monitor_id",))?;
    if command == "resume"
        && monitor_id.is_truthy()?
        && validity_status(
            &service.call_method1("get", ("monitors", &monitor_id))?,
            &now,
        )? != "active"
    {
        return Err(PyErr::from_value(
            conflict.call1(("此监控已失效，无法继续",))?,
        ));
    }
    if !job_command(
        py,
        job.downcast()?,
        &state.extract::<String>()?,
        &command,
        &now,
        conflict,
    )? {
        return Ok((job, None));
    }
    let audit = PyDict::new(py);
    audit.set_item("action", action)?;
    audit.set_item("time", now)?;
    job.call_method1("setdefault", ("controls", PyList::empty(py)))?
        .call_method1("append", (audit,))?;
    service.call_method1("put", ("jobs", &job))?;
    let status = job.get_item("status")?.extract::<String>()?;
    apply_control(service, id, &status, &monitor_id, Some(job))
}

fn apply_control<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    state: &str,
    monitor_id: &Obj<'py>,
    job: Option<Obj<'py>>,
) -> PyResult<(Obj<'py>, Option<Obj<'py>>)> {
    let py = service.py();
    if state == "cancelled" && monitor_id.is_truthy()? {
        let job = match job {
            Some(job) => job,
            None => service.call_method1("get", ("jobs", id))?,
        };
        service.call_method1("finish_monitor", (&job,))?;
    }
    if matches!(state, "paused" | "cancelled") {
        let runners = service.getattr("runners")?;
        let task = runners.call_method1("get", (id,))?;
        if active(&task)? {
            task.call_method0("cancel")?;
            // A queued runner may still be unwinding when a concurrent resume
            // arrives. Free its slot before yielding to gather; tasks retains
            // it for shutdown and Finished only removes its own registration.
            if state == "paused" && runners.call_method1("get", (id,))?.is(&task) {
                runners.del_item(id)?;
            }
            return Ok((id.clone(), Some(task)));
        }
    } else if state == "queued" {
        let monitor = if monitor_id.is_truthy()? {
            service.call_method1("get", ("monitors", monitor_id))?
        } else {
            py.None().into_bound(py)
        };
        service.call_method1("queue_job", (id, monitor))?;
    }
    Ok((id.clone(), None))
}

#[pyfunction]
pub fn scan_halt<'py>(
    service: &Obj<'py>,
    job: &Obj<'py>,
    row: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<bool> {
    let py = job.py();
    let row = if row.is(&py.NotImplemented()) {
        with_connection(&service.getattr("db")?, |db| {
            db.call_method1("execute", (jobs::CONTROL, (job.get_item("id")?,)))?
                .call_method0("fetchone")
        })?
    } else {
        row.clone()
    };
    let state = row.get_item(0)?;
    let controls = row.get_item(1)?;
    job.set_item(
        "controls",
        if controls.is_truthy()? {
            py.import("json")?.call_method1("loads", (controls,))?
        } else {
            PyList::empty(py).into_any()
        },
    )?;
    let (status, stamp) = match state.extract::<String>()?.as_str() {
        "paused" | "cancelled" | "interrupted" => return Ok(true),
        "pausing" => ("paused", "paused_at"),
        "cancelling" => ("cancelled", "finished"),
        _ => return Ok(false),
    };
    job.set_item("status", status)?;
    job.set_item("phase", status)?;
    job.set_item(stamp, clock.call0()?)?;
    service.call_method1("put", ("jobs", job))?;
    Ok(true)
}
