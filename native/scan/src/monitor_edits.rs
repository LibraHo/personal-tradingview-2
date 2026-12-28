//! Changes to a monitoring task, its frozen selection, job summaries and notification routes.
use crate::monitor_settings::{
    normalize_validity, stop_monitor, validate_schedule, validate_windows, validity_status,
};
use pyo3::{
    exceptions::PyKeyError,
    prelude::*,
    types::{PyDict, PyList},
};

pub(super) fn record<'py>(
    db: &Bound<'py, PyAny>,
    sql: &str,
    id: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let row = db
        .call_method1("execute", (sql, (id,)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Ok(None);
    }
    Ok(Some(
        db.py()
            .import("json")?
            .call_method1("loads", (row.get_item(0)?,))?
            .downcast_into()?,
    ))
}
const MONITOR: &str = "SELECT payload FROM scan_monitors WHERE id=?";
const CHECKPOINTS: &str = "DELETE FROM scan_checkpoints WHERE monitor_id=?";

pub(super) fn conflict(class: &Bound<'_, PyAny>, message: &str) -> PyResult<PyErr> {
    Ok(PyErr::from_value(class.call1((message,))?))
}

#[pyfunction]
pub fn scan_monitor_flags(
    db: &Bound<'_, PyAny>,
    id: &Bound<'_, PyAny>,
    changes: &Bound<'_, PyDict>,
    clock: &Bound<'_, PyAny>,
    dump: &Bound<'_, PyAny>,
    conflicts: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let Some(monitor) = record(db, MONITOR, id)? else {
        return Ok(false);
    };
    let now = clock.call0()?;
    if validity_status(monitor.as_any(), &now)? != "active" {
        if changes
            .as_any()
            .call_method1("get", ("enabled",))?
            .is_truthy()?
        {
            return Err(conflict(conflicts, "此监控已失效，请先修改有效期")?);
        }
        stop_monitor(changes)?;
    }
    let update = changes.copy()?;
    if monitor.contains("news_trigger")?
        && changes.contains("enabled")?
        && monitor
            .as_any()
            .get_item("enabled")?
            .ne(changes.as_any().get_item("enabled")?)?
    {
        update.set_item("news_revision", db.py().None())?;
    }
    update.set_item("updated", &now)?;
    db.call_method1(
        "execute",
        (
            "UPDATE scan_monitors SET payload=json_patch(payload,?),updated=? WHERE id=?",
            (dump.call1((update,))?, now, id),
        ),
    )?
    .getattr("rowcount")?
    .eq(1)
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn scan_monitor_edit<'py>(
    db: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    body: &Bound<'py, PyAny>,
    changed: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    uid: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
    routes: &Bound<'py, PyAny>,
    conflicts: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = db.py();
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let monitor =
        record(db, MONITOR, id)?.ok_or_else(|| PyKeyError::new_err(id.clone().unbind()))?;
    let m = monitor.as_any();
    let get = |key: &str| m.call_method1("get", (key,));
    let incoming = |key: &str| body.call_method1("get", (key,));
    let pop = |key: &str| m.call_method1("pop", (key, py.None()));
    if monitor.contains("news_trigger")? {
        for k in changed.try_iter()? {
            if !matches!(
                k?.extract::<String>()?.as_str(),
                "enabled" | "push_channel_ids"
            ) {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "新闻监控跟随缓存更新，仅支持开关和推送渠道",
                ));
            }
        }
        if changed.contains("enabled")? && get("enabled")?.ne(incoming("enabled")?)? {
            pop("news_revision")?;
        }
    }
    let now = clock.call0()?;
    let terminal = validity_status(m, &now)? != "active";
    if terminal {
        stop_monitor(&monitor)?;
    }
    if changed.contains("validity")? {
        let value = normalize_validity(py, &incoming("validity")?, None)?;
        if !value.eq(normalize_validity(py, &get("validity")?, None)?)? {
            normalize_validity(py, value.as_any(), Some(&now))?;
            monitor.set_item("validity", &value)?;
            monitor.set_item("validity_revision", uid.call0()?)?;
            if terminal {
                monitor.set_item("activated_at", &now)?;
                db.call_method1("execute", (CHECKPOINTS, (id,)))?;
            }
            pop("triggered_event_id")?;
            pop("triggered_at")?;
        }
        body.set_item("validity", value)?;
    }
    if changed.contains("enabled")?
        && body.get_item("enabled")?.is_truthy()?
        && validity_status(m, &now)? != "active"
    {
        return Err(conflict(conflicts, "此监控已失效，请先修改有效期")?);
    }
    if changed.contains("push_channel_ids")? {
        routes.call1((db, id, body.get_item("push_channel_ids")?))?;
    }
    let plan_changed = changed.contains("plan_id")?;
    if plan_changed {
        let plan_id = body.get_item("plan_id")?;
        let plan = record(db, "SELECT payload FROM scan_plans WHERE id=?", &plan_id)?
            .ok_or_else(|| PyKeyError::new_err(plan_id.unbind()))?;
        monitor.set_item("plan", &plan)?;
        monitor.set_item("plan_version", plan.as_any().get_item("version")?)?;
        monitor.set_item("activated_at", clock.call0()?)?;
        db.call_method1("execute", (CHECKPOINTS, (id,)))?;
    }
    if plan_changed
        || (changed.contains("follow_watchlists")?
            && m.call_method1("get", ("follow_watchlists", true))?
                .ne(body.get_item("follow_watchlists")?)?)
    {
        for key in ["targets", "frozen_boards", "scope_snapshot"] {
            pop(key)?;
        }
    }
    if changed.contains("session_windows")? {
        body.set_item(
            "session_windows",
            validate_windows(py, &incoming("session_windows")?)?,
        )?;
    }
    if changed.contains("schedule")? {
        body.set_item("schedule", validate_schedule(py, &incoming("schedule")?)?)?;
    }
    for key in ["enabled", "schedule", "session_windows"] {
        if changed.contains(key)? && get(key)?.ne(incoming(key)?)? {
            monitor.set_item("interval_changed_at", &now)?;
            break;
        }
    }
    for key in [
        "session_windows",
        "schedule",
        "interval_seconds",
        "plan_id",
        "trading_only",
    ] {
        if changed.contains(key)? {
            monitor.set_item("next_run", 0)?;
            pop("schedule_retry_after")?;
            pop("last_schedule_slot")?;
            break;
        }
    }
    for key in changed.try_iter()? {
        let key = key?;
        if !key.eq("push_channel_ids")? {
            monitor.set_item(&key, body.get_item(&key)?)?;
        }
    }
    let updated = clock.call0()?;
    monitor.set_item("updated", &updated)?;
    db.call_method1(
        "execute",
        (
            "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
            (dump.call1((&monitor,))?, updated, id),
        ),
    )?;
    Ok(monitor)
}

#[pyfunction]
#[pyo3(signature=(db,service,id,now,dump,routes,database=None,database_error=None))]
#[allow(clippy::too_many_arguments)]
pub fn scan_monitor_delete<'py>(
    db: &Bound<'py, PyAny>,
    service: &Bound<'py, PyAny>,
    id: &Bound<'py, PyAny>,
    now: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
    routes: &Bound<'py, PyAny>,
    database: Option<std::path::PathBuf>,
    database_error: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    if let (Some(path), Some(factory), Ok(key), Ok(stamp)) = (
        database,
        database_error,
        id.extract::<String>(),
        now.extract::<f64>(),
    ) {
        use nas_market_storage::{
            scan_checkpoint::{delete_monitor, Removal},
            with_job_connection,
        };
        crate::history::bind_sqlite(py)?;
        let outcome = py
            .allow_threads(|| {
                with_job_connection(&path, None, |connection| {
                    delete_monitor(connection, &key, stamp, true)
                })
            })
            .map_err(|e| crate::history_write::sqlite_error(factory, e))?;
        match outcome {
            Removal::Removed(ids) => return PyList::new(py, ids),
            Removal::Missing => return Err(PyKeyError::new_err(key)),
            Removal::Unsupported => {}
            Removal::NeedsRunner => unreachable!("scheduler owns all monitor runners"),
        }
    }
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let deleted = db
        .call_method1("execute", ("DELETE FROM scan_monitors WHERE id=?", (id,)))?
        .getattr("rowcount")?;
    if !deleted.is_truthy()? {
        if service
            .call_method1("monitor_deleted", (db, id))?
            .is_truthy()?
        {
            return Ok(PyList::empty(py));
        }
        return Err(PyKeyError::new_err(id.clone().unbind()));
    }
    db.call_method1(
        "execute",
        ("INSERT INTO scan_deleted_monitors VALUES(?)", (id,)),
    )?;
    routes.call1((db, id, PyList::empty(py)))?;
    db.call_method1("execute", (CHECKPOINTS, (id,)))?;
    let jobs=db.call_method1("execute",("SELECT id FROM scan_job_history WHERE json_extract(payload,'$.monitor_id')=? AND status IN ('queued','running','pausing','paused','cancelling')",(id,)))?.call_method0("fetchall")?;
    let cancelled = PyList::empty(py);
    for row in jobs.try_iter()? {
        let job_id = row?.get_item(0)?;
        let job = service.call_method1("read_job", (db, &job_id))?;
        job.set_item("status", "cancelled")?;
        job.set_item("phase", "cancelled")?;
        job.set_item("finished", now)?;
        job.set_item("updated", now)?;
        job.set_item("recoverable", false)?;
        job.set_item("error", "监控任务已删除")?;
        job.set_item("current_symbol", py.None())?;
        job.set_item("current_period", py.None())?;
        let control = PyDict::new(py);
        control.set_item("action", "cancel")?;
        control.set_item("time", now)?;
        control.set_item("reason", "monitor_deleted")?;
        job.call_method1("setdefault", ("controls", PyList::empty(py)))?
            .call_method1("append", (control,))?;
        db.call_method1(
            "execute",
            (
                "UPDATE scan_jobs SET payload=?,updated=? WHERE id=?",
                (dump.call1((&job,))?, now, &job_id),
            ),
        )?;
        db.call_method1(
            "execute",
            (
                "DELETE FROM scan_job_pending_results WHERE job_id=?",
                (&job_id,),
            ),
        )?;
        service.call_method1("store_job_summary", (db, job))?;
        cancelled.append(job_id)?;
    }
    Ok(cancelled)
}
