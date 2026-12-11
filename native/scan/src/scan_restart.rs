//! Rebuild a pre-V2 job index and restore FIFO scan workers from the last durable checkpoint.
use crate::python_db::with_connection;
use pyo3::{
    exceptions::PyKeyError,
    prelude::*,
    types::{PyDict, PyList},
};

use nas_market_storage::jobs::{QUEUE_SCHEMA, SCHEMA};
const INTERRUPTED:&str="SELECT payload FROM scan_jobs WHERE json_extract(payload,'$.status')='interrupted' AND updated>=?";
const QUEUED:&str="SELECT id,json_extract(payload,'$.monitor_id') FROM scan_jobs WHERE json_extract(payload,'$.status')='queued' ORDER BY coalesce(json_extract(payload,'$.queued_at'),json_extract(payload,'$.created')),id";

#[pyfunction]
pub fn scan_init(
    service: &Bound<'_, PyAny>,
    routes: &str,
    clock: &Bound<'_, PyAny>,
) -> PyResult<()> {
    let dbs = service.getattr("db")?;
    let py = service.py();
    with_connection(&dbs, |db| {
        db.call_method1("execute", (routes,))?;
        db.call_method1("executescript", (SCHEMA,))?;
        Ok(())
    })?;
    let (active, legacy) = with_connection(&dbs, |db| {
        db.call_method1("executescript", (QUEUE_SCHEMA,))?;
        let read = |sql: &str| db.call_method1("execute", (sql,))?.call_method0("fetchall");
        Ok((read("SELECT id FROM scan_jobs WHERE json_extract(payload,'$.status') IN ('running','pausing','cancelling')")?,
            read("SELECT id,json_extract(payload,'$.plan') FROM scan_jobs WHERE json_extract(payload,'$.fingerprint') IS NULL AND json_extract(payload,'$.plan') IS NOT NULL")?))
    })?;
    for row in active.try_iter()? {
        let job = service.call_method1("get", ("jobs", row?.get_item(0)?))?;
        let status = job.get_item("status")?;
        let next = if status.eq("pausing")? {
            "paused"
        } else if status.eq("cancelling")? {
            "cancelled"
        } else {
            "interrupted"
        };
        job.set_item("status", next)?;
        job.set_item("phase", next)?;
        if next == "paused" {
            job.set_item("finished", py.None())?
        } else {
            job.set_item("finished", clock.call0()?)?
        }
        if next == "interrupted" {
            job.set_item("recoverable", true)?;
            job.set_item("error", "服务重启，任务已中断；可继续完成剩余标的")?;
        }
        service.call_method1("put", ("jobs", &job))?;
        let monitor = job.call_method1("get", ("monitor_id",))?;
        if next == "interrupted" && monitor.is_truthy()? {
            let kw = PyDict::new(py);
            kw.set_item("last_status", "interrupted")?;
            kw.set_item("next_run", 0)?;
            kw.set_item("force_run", true)?;
            service.call_method("set_monitor_flags", (monitor,), Some(&kw))?;
        }
    }
    let json = py.import("json")?;
    let migrations = PyList::empty(py);
    let kwargs = PyDict::new(py);
    kwargs.set_item("version", 1)?;
    for row in legacy.try_iter()? {
        let row = row?;
        let prefix = if service.call_method0("feed_identity")?.is_truthy()? {
            "legacy:"
        } else {
            ""
        };
        let frozen = json.call_method1("loads", (row.get_item(1)?,))?;
        let fp = service
            .call_method("fingerprint", (frozen,), Some(&kwargs))?
            .extract::<String>()?;
        migrations.append((format!("{prefix}{fp}"), row.get_item(0)?))?;
    }
    if !migrations.is_empty() {
        with_connection(&dbs, |db| {
            db.call_method1(
                "executemany",
                (
                    "UPDATE scan_jobs SET payload=json_set(payload,'$.fingerprint',?) WHERE id=?",
                    migrations,
                ),
            )?;
            Ok(())
        })?;
    }
    with_connection(&dbs, |db| {
        let missing=db.call_method1("execute",("SELECT j.payload FROM scan_jobs j LEFT JOIN scan_job_history h ON h.id=j.id WHERE h.id IS NULL",))?.call_method0("fetchall")?;
        for row in missing.try_iter()? {
            let job = json.call_method1("loads", (row?.get_item(0)?,))?;
            service.call_method1("store_job_summary", (db, job))?;
        }
        Ok(())
    })
}
#[pyfunction]
pub fn scan_restart(service: &Bound<'_, PyAny>, clock: &Bound<'_, PyAny>) -> PyResult<()> {
    let dbs = service.getattr("db")?;
    let py = service.py();
    let cutoff = clock.call0()?.sub(600)?;
    let mut rows = service.call_method1("native_queue_rows", ("recovery", &cutoff))?;
    if rows.is_none() {
        rows = with_connection(&dbs, |db| {
            db.call_method1("execute", (INTERRUPTED, (&cutoff,)))?
                .call_method0("fetchall")
        })?;
    }
    let json = py.import("json")?;
    for row in rows.try_iter()? {
        let job = json.call_method1("loads", (row?.get_item(0)?,))?;
        let monitor = job.call_method1("get", ("monitor_id",))?;
        if monitor.is_truthy()?
            && with_connection(&dbs, |db| {
                service
                    .call_method1("monitor_deleted", (db, &monitor))?
                    .is_truthy()
            })?
        {
            continue;
        }
        if !job.call_method1("get", ("recoverable",))?.is_truthy()? {
            let reason = job.call_method1("get", ("error", ""))?.str()?;
            if !reason
                .call_method1("startswith", (("服务关闭", "服务重启"),))?
                .is_truthy()?
            {
                continue;
            }
        }
        job.set_item("status", "queued")?;
        job.set_item("phase", "queued")?;
        job.set_item("finished", py.None())?;
        job.set_item("error", py.None())?;
        let control = PyDict::new(py);
        control.set_item("action", "resume")?;
        control.set_item("time", clock.call0()?)?;
        control.set_item("reason", "service_restart")?;
        job.call_method1("setdefault", ("controls", PyList::empty(py)))?
            .call_method1("append", (control,))?;
        service.call_method1("put", ("jobs", job))?;
        if monitor.is_truthy()? {
            let flags = PyDict::new(py);
            flags.set_item("force_run", false)?;
            service.call_method("set_monitor_flags", (monitor,), Some(&flags))?;
        }
    }
    let mut queued = service.call_method1("native_queue_rows", ("startup",))?;
    if queued.is_none() {
        queued = with_connection(&dbs, |db| {
            db.call_method1("execute", (QUEUED,))?
                .call_method0("fetchall")
        })?;
    }
    for row in queued.try_iter()? {
        let row = row?;
        let id = row.get_item(0)?;
        let monitor = row.get_item(1)?;
        let current = if monitor.is_truthy()? {
            match service.call_method1("get", ("monitors", monitor)) {
                Err(e) if e.is_instance_of::<PyKeyError>(py) => continue,
                result => result?,
            }
        } else {
            py.None().into_bound(py)
        };
        service.call_method1("queue_job", (id, current))?;
    }
    Ok(())
}
