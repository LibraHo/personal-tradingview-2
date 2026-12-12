//! Request validation, compatibility and freezing of one scan. The file and
//! connection paths use the same policy, including the order of lazy reads.
use crate::{
    history::bind_sqlite,
    history_write::{sqlite_error, value},
    job_store::cell,
    monitor_settings::validity_status,
    python_db::with_connection,
    scan_audit::{scan_fingerprint, scan_job_summary_row, scan_queued_job, scan_scope_snapshot},
    scan_execution::needs_raw_prices,
    scan_scheduler::scan_updated_monitor,
};
use nas_market_storage::{scan_submit as store, SqlValue};
use nas_market_trading::sha256_hex;
use pyo3::{
    exceptions::{PyTypeError, PyValueError},
    prelude::*,
    types::{PyDict, PyFloat, PyInt, PyString, PyTuple},
};
use std::path::PathBuf;
type Obj<'py> = Bound<'py, PyAny>;
type Claim = Option<(String, Option<&'static str>)>;

fn query<'py>(db: &Obj<'py>, sql: &str, params: impl IntoPyObject<'py>) -> PyResult<Obj<'py>> {
    db.call_method1("execute", (sql, params))?
        .call_method0("fetchone")
}

fn scope<'py>(plan: &Obj<'py>) -> PyResult<Obj<'py>> {
    let default = PyDict::new(plan.py());
    default.set_item("kind", "all")?;
    plan.call_method1("get", ("scope", default))
}

fn workspace<'py>(py: Python<'py>, raw: Option<Obj<'py>>) -> PyResult<Obj<'py>> {
    match raw {
        None => Ok(PyDict::new(py).into_any()),
        Some(text) => py.import("json")?.call_method1("loads", (text,)),
    }
}

#[pyfunction]
pub fn scan_job_fingerprint<'py>(
    service: &Obj<'py>,
    plan: &Obj<'py>,
    legacy: bool,
    version: &Obj<'py>,
    dump: &Obj<'py>,
) -> PyResult<String> {
    let py = plan.py();
    let json = py.import("json")?;
    let selection = json
        .call_method1("loads", (dump.call1((scope(plan)?,))?,))?
        .downcast_into::<PyDict>()?;
    let kind = selection.as_any().call_method1("get", ("kind", "all"))?;
    let data = if kind.eq("all")? || kind.eq("groups")? || kind.eq("favorites")? {
        let row = with_connection(&service.getattr("db")?, |db| {
            db.call_method1("execute", (store::WORKSPACE,))?
                .call_method0("fetchone")
        })?;
        workspace(
            py,
            if row.is_none() {
                None
            } else {
                Some(row.get_item(0)?)
            },
        )?
    } else {
        py.None().into_bound(py)
    };
    let timing = if version.is_none() {
        service.call_method1("timing_version", (plan,))?
    } else {
        version.clone()
    };
    let content = scan_fingerprint(
        plan,
        &selection,
        &data,
        &service.call_method0("feed_identity")?,
        &timing,
        legacy,
    )?;
    // The existing receipts hash sorted CPython JSON, including its float
    // formatting and spaces. Preserve that encoding when checking older jobs.
    let opts = PyDict::new(py);
    opts.set_item("sort_keys", true)?;
    opts.set_item("ensure_ascii", false)?;
    let raw = json
        .call_method("dumps", (content,), Some(&opts))?
        .extract::<String>()?;
    Ok(sha256_hex(raw.as_bytes()))
}

fn conflict(module: &Obj<'_>, message: &str) -> PyResult<PyErr> {
    Ok(PyErr::from_value(
        module.call_method1("JobConflict", (message,))?,
    ))
}

#[pyfunction]
pub fn scan_retry_request<'py>(
    service: &Obj<'py>,
    id: &Obj<'py>,
    module: &Obj<'py>,
) -> PyResult<(Obj<'py>, Obj<'py>)> {
    let parent = service.call_method1("get", ("jobs", id))?;
    let status = parent.get_item("status")?;
    if !status.eq("failed")? && !status.eq("partial")? {
        return Err(conflict(module, "仅执行失败或部分完成的任务可以重试")?);
    }
    let monitor_id = parent.call_method1("get", ("monitor_id",))?;
    let monitor = if monitor_id.is_truthy()? {
        service.call_method1("get", ("monitors", monitor_id))?
    } else {
        service.py().None().into_bound(service.py())
    };
    if monitor.is_truthy()?
        && validity_status(&monitor, &module.getattr("time")?.call_method0("time")?)? != "active"
    {
        return Err(conflict(module, "此监控已失效，无法重试")?);
    }
    Ok((parent, monitor))
}

#[pyclass(frozen)]
pub struct ScanSubmission {
    service: Py<PyAny>,
    module: Py<PyAny>,
    plan: Py<PyAny>,
    monitor: Py<PyAny>,
    parent: Py<PyAny>,
    source: Py<PyAny>,
    schedule: Py<PyAny>,
    monitor_id: Py<PyAny>,
    fingerprint: String,
    request: Option<String>,
    now: Py<PyAny>,
    fresh_since: Option<f64>,
}

impl ScanSubmission {
    fn allocate(&self, py: Python<'_>) -> PyResult<String> {
        self.module.bind(py).call_method0("uid")?.extract()
    }

    fn compatible<'py>(&self, previous: &Obj<'py>, timing: &Obj<'py>) -> PyResult<bool> {
        let py = previous.py();
        if self.parent.bind(py).is_truthy()? {
            return Ok(false);
        }
        let service = self.service.bind(py);
        let plan = self.plan.bind(py);
        let options = PyDict::new(py);
        options.set_item("version", timing)?;
        let current = service.call_method("fingerprint", (plan,), Some(&options))?;
        options.clear();
        options.set_item("legacy_timing", true)?;
        let legacy = service.call_method("fingerprint", (plan,), Some(&options))?;
        Ok(previous.eq(current)? || previous.eq(legacy)?)
    }

    fn scheduled<'py>(&self, raw: &Obj<'py>, id: &str) -> PyResult<Option<(Obj<'py>, Obj<'py>)>> {
        let py = raw.py();
        let module = self.module.bind(py);
        let changes = self.schedule.bind(py).downcast::<PyDict>()?.copy()?;
        changes.set_item("last_job", id)?;
        scan_updated_monitor(
            raw,
            self.monitor.bind(py).downcast()?,
            &changes,
            &module.getattr("time")?.getattr("time")?,
            &module.getattr("dump")?,
        )
    }

    fn serialize<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        raw: Option<Obj<'py>>,
    ) -> PyResult<(Obj<'py>, Bound<'py, PyTuple>)> {
        let module = self.module.bind(py);
        let service = self.service.bind(py);
        let clock = module.getattr("time")?.getattr("time")?;
        let dump = module.getattr("dump")?;
        let loads = py.import("json")?.getattr("loads")?;
        let copy = |v: &Obj<'py>| loads.call1((dump.call1((v,))?,));
        let plan = self.plan.bind(py);
        let monitor = self.monitor.bind(py);
        let none = py.None().into_bound(py);
        let frozen = monitor.is_truthy()?
            && !monitor
                .call_method1("get", ("follow_watchlists", true))?
                .is_truthy()?;
        let selection = scope(plan)?;
        let snapshot = scan_scope_snapshot(
            &selection,
            &workspace(py, raw)?,
            if frozen { monitor } else { &none },
            &clock,
        )?;
        let payload = copy(plan)?;
        let owner = if monitor.is_truthy()? {
            copy(monitor)?
        } else {
            none
        };
        let effective = module.call_method1("execution_plan", (plan,))?;
        let timing = service.call_method1("timing_version", (plan,))?;
        let feed = service.call_method0("feed_identity")?;
        let sources = service.call_method1(
            "market_sources",
            (
                selection.call_method1("get", ("market",))?,
                needs_raw_prices(plan)?,
            ),
        )?;
        let job = scan_queued_job(
            id,
            &payload,
            &owner,
            self.parent.bind(py),
            self.schedule.bind(py),
            PyString::new(py, &self.fingerprint).as_any(),
            self.now.bind(py),
            self.source.bind(py),
            &snapshot,
            &effective,
            &timing,
            &feed,
            &sources,
        )?;
        Ok((
            dump.call1((&job,))?,
            scan_job_summary_row(&job, &clock, &dump)?,
        ))
    }

    fn outcome(&self, py: Python<'_>, result: store::Outcome) -> PyResult<Claim> {
        match result {
            store::Outcome::Skipped => Ok(None),
            store::Outcome::Conflict(msg) => Err(conflict(self.module.bind(py), msg)?),
            store::Outcome::Job { id, reason } => Ok(Some((id, reason))),
        }
    }
}

#[pymethods]
impl ScanSubmission {
    #[new]
    #[allow(clippy::too_many_arguments)]
    fn new<'py>(
        service: &Obj<'py>,
        plan: &Obj<'py>,
        monitor: &Obj<'py>,
        request: &Obj<'py>,
        force: bool,
        reuse: &Obj<'py>,
        source: &Obj<'py>,
        parent: &Obj<'py>,
        schedule: &Obj<'py>,
        module: &Obj<'py>,
    ) -> PyResult<Self> {
        let py = service.py();
        module.call_method1("validate_plan", (plan,))?;
        let retry = parent.is_truthy()?;
        let fingerprint = if retry {
            let key = format!("retry:{}", parent.get_item("id")?.extract::<String>()?);
            if parent
                .call_method1("get", ("market_feed", ""))?
                .ne(service.call_method0("feed_identity")?)?
            {
                return Err(conflict(module, "行情源或复权口径已变更，请发起新扫描")?);
            }
            if parent
                .call_method1("get", ("timing_version", 1))?
                .ne(service.call_method1("timing_version", (plan,))?)?
            {
                return Err(conflict(module, "K 线时间口径已更新，请发起新扫描")?);
            }
            key
        } else {
            service.call_method1("fingerprint", (plan,))?.extract()?
        };
        let monitor_id = if monitor.is_truthy()? {
            monitor.get_item("id")?
        } else {
            py.None().into_bound(py)
        };
        let now = module.getattr("time")?.call_method0("time")?;
        let request = if retry {
            PyString::new(py, &fingerprint).into_any()
        } else {
            request.clone()
        };
        if !request.is_none()
            && (!request.is_instance_of::<PyString>() || !(1..=128).contains(&request.len()?))
        {
            return Err(PyValueError::new_err("request_id 长度须为 1–128"));
        }
        let fresh_since = if !force && !monitor.is_truthy()? && reuse.gt(0)? {
            Some(now.sub(reuse)?.extract()?)
        } else {
            None
        };
        Ok(Self {
            service: service.clone().unbind(),
            module: module.clone().unbind(),
            plan: plan.clone().unbind(),
            monitor: monitor.clone().unbind(),
            parent: parent.clone().unbind(),
            source: source.clone().unbind(),
            schedule: schedule.clone().unbind(),
            monitor_id: monitor_id.unbind(),
            fingerprint,
            request: request.extract()?,
            now: now.unbind(),
            fresh_since,
        })
    }

    fn file_compatible(&self, py: Python<'_>) -> PyResult<bool> {
        let id = self.plan.bind(py).call_method1("get", ("id",))?;
        let monitor = self.monitor_id.bind(py);
        Ok(
            (monitor.is_none() || monitor.is_exact_instance_of::<PyString>())
                && (id.is_none()
                    || id.is_exact_instance_of::<PyString>()
                    || id.is_exact_instance_of::<PyFloat>()
                    || (id.is_exact_instance_of::<PyInt>() && id.extract::<i64>().is_ok())),
        )
    }

    fn submit<'py>(slf: &Bound<'py, Self>) -> PyResult<Obj<'py>> {
        let py = slf.py();
        let submission = slf.borrow();
        let service = submission.service.bind(py);
        let module = submission.module.bind(py);
        let cache = module.getattr("native_cache")?;
        let result = with_connection(&service.getattr("db")?, |db| {
            let submit = cache.getattr("job_submit")?;
            if !submit.is_none()
                && submission.file_compatible(py)?
                && !crate::history_write::has_adapters(
                    py,
                    [
                        py.get_type::<pyo3::types::PyBytes>(),
                        py.None().bind(py).get_type(),
                    ],
                )?
            {
                let path = module
                    .call_method1("storage_path", (db, service.getattr("native_database")?))?;
                if !path.is_none() {
                    let timeout = db
                        .call_method1("execute", ("PRAGMA busy_timeout",))?
                        .call_method0("fetchone")?
                        .get_item(0)?;
                    return submit.call1((path, timeout, slf, cache.getattr("database_error")?));
                }
            }
            use pyo3::IntoPyObjectExt;
            submission.claim(db)?.into_bound_py_any(py)
        })?;
        submission.finish(py, &result)
    }

    // The caller exits its connection manager before dispatch, so a rollback
    // or failed commit never leaves an in-memory worker without a durable job.
    fn finish<'py>(&self, py: Python<'py>, result: &Obj<'py>) -> PyResult<Obj<'py>> {
        if result.is_none() {
            return Ok(result.clone());
        }
        let service = self.service.bind(py);
        let id = result.get_item(0)?;
        let reason = result.get_item(1)?;
        if reason.is_none() {
            service.call_method1("queue_job", (&id, self.monitor.bind(py)))?;
        }
        service.call_method1("job_view", (id, !reason.is_none(), reason))
    }

    fn claim(&self, db: &Obj<'_>) -> PyResult<Claim> {
        let py = db.py();
        let monitor = self.monitor_id.bind(py);
        let now = self.now.bind(py);
        let hash = self.fingerprint.as_str();
        let scheduled = !self.schedule.bind(py).is_none();
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        let deleted = monitor.is_truthy()? && !query(db, store::DELETED, (monitor,))?.is_none();
        let job_id = |row: Obj<'_>| -> PyResult<Option<String>> {
            if row.is_none() {
                Ok(None)
            } else {
                Ok(Some(row.get_item(0)?.extract()?))
            }
        };
        let selected = store::select::<PyErr>(
            deleted,
            scheduled,
            || {
                let Some(key) = &self.request else {
                    return Ok(None);
                };
                let row = query(db, store::RECEIPT, (key,))?;
                if row.is_none() {
                    return Ok(None);
                }
                let previous = row.get_item(0)?;
                let id = row.get_item(1)?;
                let matches = if previous.eq(hash)? {
                    true
                } else {
                    let stored = query(db, store::TIMING, (&id,))?;
                    !stored.is_none() && self.compatible(&previous, &stored.get_item(0)?)?
                };
                Ok(Some((id.extract()?, matches)))
            },
            || job_id(query(db, store::ACTIVE, (hash, monitor))?),
            || match self.fresh_since {
                Some(since) => job_id(query(db, store::FRESH, (hash, now, since))?),
                None => Ok(None),
            },
            || self.allocate(py),
        )?;
        let (id, reason) = match selected {
            store::Selection::Return(outcome) => return self.outcome(py, outcome),
            store::Selection::Claim { id, reason } => (id, reason),
        };
        if scheduled {
            let row = query(db, store::MONITOR, (monitor,))?;
            if row.is_none() {
                return Ok(None);
            }
            let Some((payload, updated)) = self.scheduled(&row.get_item(0)?, &id)? else {
                return Ok(None);
            };
            db.call_method1(
                "execute",
                (store::UPDATE_MONITOR, (payload, updated, monitor)),
            )?;
        }
        if reason.is_none() {
            let row = db
                .call_method1("execute", (store::WORKSPACE,))?
                .call_method0("fetchone")?;
            let raw = if row.is_none() {
                None
            } else {
                Some(row.get_item(0)?)
            };
            let (payload, summary) = self.serialize(py, &id, raw)?;
            db.call_method1("execute", (store::INSERT, (&id, payload, now)))?;
            db.call_method1("execute", (store::HISTORY, summary))?;
        }
        if let Some(key) = &self.request {
            db.call_method1("execute", (store::REMEMBER, (key, hash, &id, now)))?;
        }
        Ok(Some((id, reason)))
    }
}

/// The SQLite writer may wait for another submitting thread. Only acquire
/// the GIL for the lazily evaluated job, compatibility and monitor codecs.
#[pyfunction]
pub fn job_submit(
    py: Python<'_>,
    path: PathBuf,
    timeout: u64,
    submission: &ScanSubmission,
    error: &Obj<'_>,
) -> PyResult<Claim> {
    bind_sqlite(py)?;
    let monitor = submission.monitor_id.bind(py).extract::<Option<String>>()?;
    let q = store::Submit {
        path: &path,
        timeout,
        fingerprint: &submission.fingerprint,
        monitor: monitor.as_deref(),
        request: submission.request.as_deref(),
        now: submission.now.bind(py).extract()?,
        fresh_since: submission.fresh_since,
        scheduled: !submission.schedule.bind(py).is_none(),
    };
    let result = py.allow_threads(|| {
        store::submit(
            q,
            || Python::with_gil(|py| submission.allocate(py)),
            |hash, timing| {
                Python::with_gil(|py| {
                    submission.compatible(cell(py, hash)?.bind(py), cell(py, timing)?.bind(py))
                })
            },
            |raw, id| {
                Python::with_gil(|py| {
                    submission
                        .scheduled(cell(py, raw)?.bind(py), id)?
                        .map(|(payload, time)| Ok((payload.extract()?, time.extract()?)))
                        .transpose()
                })
            },
            |id, workspace| {
                Python::with_gil(|py| {
                    let raw = workspace
                        .map(|v| cell(py, v).map(|o| o.into_bound(py)))
                        .transpose()?;
                    let (payload, row) = submission.serialize(py, id, raw)?;
                    let mut summary = [const { SqlValue::Null }; 7];
                    for (index, field) in summary.iter_mut().enumerate() {
                        *field = value(&row.get_item(index)?).ok_or_else(|| {
                            PyTypeError::new_err("unsupported scan history field")
                        })?;
                    }
                    Ok((payload.extract()?, summary))
                })
            },
        )
    });
    match result {
        Err(store::Error::Sql(e)) => Err(sqlite_error(error, e)),
        Err(store::Error::Input(e)) => Err(e),
        Ok(outcome) => submission.outcome(py, outcome),
    }
}
