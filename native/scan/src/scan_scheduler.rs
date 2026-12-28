//! One scheduler tick. Hold no SQLite transaction across a market-calendar await.
use crate::{
    history::bind_sqlite,
    history_write::{sqlite_error, value},
    job_store::cell,
    monitor_settings::validity_status,
    python_db::with_connection,
    scan_audit::scan_scope_snapshot,
    scan_execution_scope::markets,
    session_compat::{monitor_scope_markets, monitor_symbol_market},
};
use nas_market_storage::{scan_schedule as schedule, scan_submit::WORKSPACE};
use std::path::PathBuf;
type Obj<'py> = Bound<'py, PyAny>;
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
    fn new<'py>(
        db: &Obj<'py>,
        path: &Obj<'py>,
        error: &Obj<'py>,
        clock: &Obj<'py>,
    ) -> PyResult<Self> {
        let py = db.py();
        let now = clock.call0()?;
        let active = PySet::empty(py)?;
        let monitors = PyList::empty(py);
        let loads = py.import("json")?.getattr("loads")?;
        if let (Some(file), Some(at)) = (path.extract::<Option<PathBuf>>()?, value(&now)) {
            bind_sqlite(py)?;
            let timeout = db
                .call_method1("execute", ("PRAGMA busy_timeout",))?
                .call_method0("fetchone")?
                .get_item(0)?
                .extract()?;
            let snapshot = py
                .allow_threads(|| schedule::snapshot(&file, timeout, at))
                .map_err(|e| sqlite_error(error, e))?;
            for owner in snapshot.active {
                active.add(cell(py, owner)?)?;
            }
            for raw in snapshot.monitors {
                monitors.append(loads.call1((cell(py, raw)?,))?)?;
            }
        } else {
            db.call_method1("execute", (schedule::EXPIRE, (&now, &now, &now)))?;
            for row in db
                .call_method1("execute", (schedule::OWNERS,))?
                .try_iter()?
            {
                active.add(row?.get_item(0)?)?;
            }
            for row in db
                .call_method1("execute", (schedule::MONITORS,))?
                .try_iter()?
            {
                monitors.append(loads.call1((row?.get_item(0)?,))?)?;
            }
        }
        Ok(Self {
            monitors: monitors.as_any().try_iter()?.unbind(),
            active: active.unbind(),
            clock: clock.clone().unbind(),
        })
    }
    #[staticmethod]
    fn due<'py>(
        service: &Obj<'py>,
        monitor: &Obj<'py>,
        now: &Obj<'py>,
    ) -> PyResult<Option<(Obj<'py>, Option<i64>)>> {
        // News is handled inside the same tick, before market calendars or price subscriptions.
        if monitor
            .call_method1("get", ("news_trigger",))?
            .is_truthy()?
            || validity_status(monitor, now)? != "active"
        {
            return Ok(None);
        }
        let slot = if monitor.call_method1("get", ("schedule",))?.is_truthy()? {
            let slot = (now.extract::<f64>()? / 60.).floor() as i64 * 60;
            if monitor
                .call_method1("get", ("last_schedule_slot", 0))?
                .ge(slot)?
            {
                return Ok(None);
            }
            Some(slot)
        } else {
            None
        };
        Ok(Some((
            service.call_method1("monitor_markets", (monitor,))?,
            slot,
        )))
    }
    #[staticmethod]
    fn submit<'py>(
        service: &Obj<'py>,
        monitor: &Obj<'py>,
        due: &Obj<'py>,
    ) -> PyResult<Option<Obj<'py>>> {
        if !due.get_item(0)?.is_truthy()? {
            return Ok(None);
        }
        let options = PyDict::new(service.py());
        options.set_item("schedule_update", Self::changes(&due.get_item(1)?)?)?;
        Ok(Some(service.call_method(
            "submit",
            (monitor.get_item("plan")?, monitor),
            Some(&options),
        )?))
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

/// Frozen targets keep their original markets even if the underlying groups change.
/// Live group monitors and the read-only list share the submission scope resolver.
#[pyfunction]
pub fn scan_monitor_markets<'py>(
    service: &Obj<'py>,
    monitor: &Obj<'py>,
    workspace: &Obj<'py>,
    zones: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = monitor.py();
    let scope = monitor
        .get_item("plan")?
        .call_method1("get", ("scope", PyDict::new(py)))?;
    if !monitor
        .call_method1("get", ("follow_watchlists", true))?
        .is_truthy()?
    {
        let targets = monitor.call_method1("get", ("targets",))?;
        if !targets.is_none() {
            return Ok(markets(&targets)?.into_any());
        }
    }
    let kind = scope.call_method1("get", ("kind",))?;
    if scope.call_method1("get", ("market",))?.is_truthy()?
        || kind.eq("symbols")?
        || kind.eq("members")?
    {
        return monitor_scope_markets(&scope, zones);
    }
    let saved = if workspace.is_none() {
        let row = with_connection(&service.getattr("db")?, |db| {
            db.call_method1("execute", (WORKSPACE,))?
                .call_method0("fetchone")
        })?;
        if row.is_none() {
            PyDict::new(py).into_any()
        } else {
            py.import("json")?
                .call_method1("loads", (row.get_item(0)?,))?
        }
    } else {
        workspace.clone()
    };
    let snapshot = scan_scope_snapshot(&scope, &saved, &py.None().into_bound(py), clock)?;
    let selected = PySet::empty(py)?;
    for group in snapshot.get_item("selected_groups")?.try_iter()? {
        for symbol in group?.get_item("symbols")?.try_iter()? {
            selected.add(monitor_symbol_market(&symbol?)?)?;
        }
    }
    Ok(selected.into_any())
}

use crate::scan_io::{Io, ScanRequest};

#[pyfunction]
pub fn scan_monitor_due(service: Py<PyAny>, monitor: Py<PyAny>, now: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        let candidate = Python::with_gil(|py| -> PyResult<_> {
            let Some((markets, slot)) =
                ScanScheduleTick::due(service.bind(py), monitor.bind(py), now.bind(py))?
            else {
                return Ok(None);
            };
            let markets = markets
                .try_iter()?
                .map(|v| v.map(Bound::unbind))
                .collect::<PyResult<Vec<_>>>()?;
            Ok(Some((markets, slot)))
        })?;
        if let Some((markets, slot)) = candidate {
            for market in markets {
                let check = Python::with_gil(|py| {
                    service
                        .bind(py)
                        .call_method1(
                            "monitor_session",
                            (monitor.bind(py), market, now.bind(py), slot.is_some()),
                        )
                        .map(Bound::unbind)
                })?;
                let session = io.wait(check).await?;
                if Python::with_gil(|py| session.bind(py).is_truthy())? {
                    return Python::with_gil(|py| {
                        Ok((true, slot).into_pyobject(py)?.into_any().unbind())
                    });
                }
            }
        }
        Python::with_gil(|py| Ok((false, py.None()).into_pyobject(py)?.into_any().unbind()))
    })
}

async fn schedule_one(
    io: &Io,
    service: &Py<PyAny>,
    monitor: &Py<PyAny>,
    now: &Py<PyAny>,
) -> PyResult<()> {
    let news = Python::with_gil(|py| {
        monitor
            .bind(py)
            .call_method1("get", ("news_trigger",))?
            .is_truthy()
    })?;
    if news {
        let check = Python::with_gil(|py| {
            service
                .bind(py)
                .call_method1("news_tick", (monitor.bind(py),))
                .map(Bound::unbind)
        })?;
        io.wait(check).await?;
        return Ok(());
    }
    let check = Python::with_gil(|py| {
        service
            .bind(py)
            .call_method1("monitor_due", (monitor.bind(py), now.bind(py)))
            .map(Bound::unbind)
    })?;
    let due = io.wait(check).await?;
    let pending = Python::with_gil(|py| {
        ScanScheduleTick::submit(service.bind(py), monitor.bind(py), due.bind(py))
            .map(|v| v.map(Bound::unbind))
    })?;
    if let Some(pending) = pending {
        io.wait(pending).await?;
    }
    Ok(())
}

async fn run_tick(
    io: &Io,
    tick: Py<ScanScheduleTick>,
    service: &Py<PyAny>,
    app: &Py<PyAny>,
) -> PyResult<()> {
    while let Some((monitor, now)) = Python::with_gil(|py| {
        tick.borrow(py)
            .__next__(py)
            .map(|v| v.map(|(m, n)| (m.unbind(), n.unbind())))
    })? {
        if let Err(error) = schedule_one(io, service, &monitor, &now).await {
            if !Python::with_gil(|py| error.is_instance_of::<pyo3::exceptions::PyException>(py)) {
                return Err(error);
            }
            Python::with_gil(|py| {
                let app = app.bind(py);
                ScanScheduleTick::failure(
                    service.bind(py),
                    monitor.bind(py),
                    now.bind(py),
                    error.value(py),
                    &app.getattr("uid")?,
                    &app.getattr("time")?.getattr("time")?,
                    &app.getattr("dump")?,
                )
            })?;
        }
    }
    Ok(())
}

#[pyfunction]
pub fn scan_schedule_run(
    tick: Py<ScanScheduleTick>,
    service: Py<PyAny>,
    app: Py<PyAny>,
) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        run_tick(&io, tick, &service, &app).await?;
        Ok(Python::with_gil(|py| py.None()))
    })
}

/// A tick owns only its snapshot. The timer is outside the failure handler,
/// so cancellation and shutdown never start another scheduling cycle.
#[pyfunction]
pub fn scan_schedule_loop(service: Py<PyAny>, app: Py<PyAny>) -> ScanRequest {
    ScanRequest::new(move |io| async move {
        loop {
            let tick = Python::with_gil(|py| {
                service
                    .bind(py)
                    .call_method0("schedule_tick")?
                    .extract::<Py<ScanScheduleTick>>()
            });
            let result = match tick {
                Ok(tick) => run_tick(&io, tick, &service, &app).await,
                Err(error) => Err(error),
            };
            let delay = Python::with_gil(|py| -> PyResult<_> {
                if let Err(error) = result {
                    if !error.is_instance_of::<pyo3::exceptions::PyException>(py) {
                        return Err(error);
                    }
                    let kw = PyDict::new(py);
                    kw.set_item("exc_info", error.value(py))?;
                    py.import("logging")?.call_method(
                        "exception",
                        ("Scanner scheduler failed",),
                        Some(&kw),
                    )?;
                }
                Ok(app
                    .bind(py)
                    .getattr("asyncio")?
                    .call_method1("sleep", (5,))?
                    .unbind())
            })?;
            io.wait(delay).await?;
        }
    })
}
