//! One scheduler tick. Hold no SQLite transaction across a market-calendar await.
use crate::{monitor_settings::validity_status, python_db::with_connection};
use pyo3::{
    prelude::*,
    types::{PyDict, PyIterator, PyList, PySet},
};

#[pyclass]
pub struct ScanScheduleTick {
    monitors: Py<PyIterator>,
    active: Py<PySet>,
    clock: Py<PyAny>,
}
#[pymethods]
impl ScanScheduleTick {
    #[new]
    fn new(service: &Bound<'_, PyAny>, clock: &Bound<'_, PyAny>) -> PyResult<Self> {
        let py = service.py();
        let active = with_connection(&service.getattr("db")?, |db| {
            let now = clock.call0()?;
            db.call_method1("execute",("UPDATE scan_monitors SET payload=json_set(payload,'$.enabled',json('false'),'$.next_run',0,'$.force_run',json('false'),'$.updated',?),updated=? WHERE json_extract(payload,'$.enabled') AND json_extract(payload,'$.validity.mode')='until' AND json_extract(payload,'$.validity.expires_at')<=?",(&now,&now,&now)))?;
            let active = PySet::empty(py)?;
            let rows=db.call_method1("execute",("SELECT json_extract(payload,'$.monitor_id') FROM scan_jobs WHERE json_extract(payload,'$.status') IN ('running','queued','pausing','paused','cancelling')",))?;
            for row in rows.try_iter()? {
                active.add(row?.get_item(0)?)?
            }
            Ok(active)
        })?;
        Ok(Self {
            monitors: service
                .call_method1("list", ("monitors",))?
                .try_iter()?
                .unbind(),
            active: active.unbind(),
            clock: clock.clone().unbind(),
        })
    }
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
        let mut it = self.monitors.bind(py).clone();
        for item in &mut it {
            let m = item?;
            let now = self.clock.bind(py).call0()?;
            if m.get_item("enabled")?.is_truthy()?
                && !self.active.bind(py).contains(m.get_item("id")?)?
                && (m.call_method1("get", ("schedule",))?.is_truthy()?
                    || !m.call_method1("get", ("next_run", 0))?.gt(&now)?)
                && !m
                    .call_method1("get", ("schedule_retry_after", 0))?
                    .gt(&now)?
            {
                return Ok(Some((m, now)));
            }
        }
        Ok(None)
    }
    #[staticmethod]
    fn changes<'py>(slot: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyDict>> {
        let data = PyDict::new(slot.py());
        data.set_item("force_run", false)?;
        data.set_item("schedule_retry_after", 0)?;
        if !slot.is_none() {
            data.set_item("last_schedule_slot", slot)?
        }
        Ok(data)
    }
    #[staticmethod]
    fn failure(
        service: &Bound<'_, PyAny>,
        monitor: &Bound<'_, PyAny>,
        now: &Bound<'_, PyAny>,
        error: &Bound<'_, PyAny>,
        uid: &Bound<'_, PyAny>,
        clock: &Bound<'_, PyAny>,
        dump: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let py = service.py();
        with_connection(&service.getattr("db")?, |db| {
            db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
            let id = uid.call0()?;
            let finished = clock.call0()?;
            let changes = PyDict::new(py);
            changes.set_item("last_error", error.str()?)?;
            changes.set_item("last_status", "failed")?;
            changes.set_item("last_job", &id)?;
            changes.set_item("last_run", &finished)?;
            changes.set_item(
                "next_run",
                finished.add(monitor.get_item("interval_seconds")?)?,
            )?;
            changes.set_item("schedule_retry_after", finished.add(30)?)?;
            use nas_market_storage::scan_submit::{MONITOR, UPDATE_MONITOR};
            let monitor_id = monitor.get_item("id")?;
            let row = db
                .call_method1("execute", (MONITOR, (&monitor_id,)))?
                .call_method0("fetchone")?;
            if row.is_none() {
                return Ok(());
            }
            let Some((payload, updated)) = scan_updated_monitor(
                &row.get_item(0)?,
                monitor.downcast()?,
                &changes,
                clock,
                dump,
            )?
            else {
                return Ok(());
            };
            db.call_method1("execute", (UPDATE_MONITOR, (payload, updated, monitor_id)))?;
            let job = PyDict::new(py);
            job.set_item("id", &id)?;
            job.set_item("plan", monitor.get_item("plan")?)?;
            job.set_item("monitor_id", monitor.get_item("id")?)?;
            job.set_item("source", "monitor")?;
            job.set_item(
                "fingerprint",
                format!("schedule-error:{}", id.extract::<String>()?),
            )?;
            job.set_item("push_audit_version", 1)?;
            job.set_item("status", "failed")?;
            job.set_item("phase", "failed")?;
            for k in ["created", "started"] {
                job.set_item(k, now)?
            }
            for k in ["updated", "finished"] {
                job.set_item(k, &finished)?
            }
            job.set_item("total", 0)?;
            job.set_item("done", 0)?;
            job.set_item("error", format!("调度检查失败：{}", error.str()?))?;
            job.set_item("results", PyList::empty(py))?;
            job.set_item("failures", PyList::empty(py))?;
            job.set_item("matched_count", 0)?;
            db.call_method1(
                "execute",
                (
                    "INSERT INTO scan_jobs VALUES(?,?,?)",
                    (id, dump.call1((&job,))?, finished),
                ),
            )?;
            service.call_method1("store_job_summary", (db, job))?;
            Ok(())
        })
    }
}
#[pyfunction]
pub fn scan_updated_monitor<'py>(
    raw: &Bound<'py, PyAny>,
    snapshot: &Bound<'py, PyDict>,
    changes: &Bound<'py, PyDict>,
    clock: &Bound<'py, PyAny>,
    dump: &Bound<'py, PyAny>,
) -> PyResult<Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>> {
    let prior = raw.py().import("json")?.call_method1("loads", (raw,))?;
    if prior.ne(snapshot)? || !snapshot.as_any().get_item("enabled")?.is_truthy()? {
        return Ok(None);
    }
    let now = clock.call0()?;
    if validity_status(snapshot, &now)? != "active" {
        return Ok(None);
    }
    let next = snapshot.copy()?;
    next.update(changes.as_mapping())?;
    next.set_item("updated", &now)?;
    Ok(Some((dump.call1((next,))?, now)))
}
