//! Compose scanner monitor list and detail responses from the caller's SQLite view.
use crate::{
    monitor_settings,
    notification_bindings::{notification_channel_configs, notification_legacy_route},
};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList},
};

// Unary plus drops the id column's TEXT affinity so SQLite can seek the two JSON expression indexes.
const ROWS: &str = include_str!("../../storage/src/monitor_rows.sql");

#[pyfunction(signature=(db,ident=None))]
pub fn notification_monitor_routes<'py>(
    db: &Bound<'py, PyAny>,
    ident: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    let mut sql = ROWS.to_owned();
    if ident.is_some() {
        sql.push_str(" WHERE m.id=?");
    }
    sql.push_str(" ORDER BY m.updated DESC");
    let rows = if let Some(id) = ident {
        db.call_method1("execute", (sql, (id,)))?
    } else {
        db.call_method1("execute", (sql,))?
    }
    .call_method0("fetchall")?;
    let channels = notification_channel_configs(db)?;
    let loads = py.import("json")?.getattr("loads")?;
    let result = PyList::empty(py);
    for row in rows.try_iter()? {
        let row = row?;
        let monitor = loads.call1((row.get_item(0)?,))?;
        for (index, field) in [(2, "active_job"), (3, "last_completed_job")] {
            let raw = row.get_item(index)?;
            let job = if raw.is_truthy()? {
                Some(loads.call1((raw,))?)
            } else {
                None
            };
            let summary = PyDict::new(py);
            if let Some(job) = job.filter(|j| !j.is_none()) {
                if job.is_truthy()? {
                    for k in [
                        "id",
                        "status",
                        "done",
                        "total",
                        "matched_count",
                        "failure_count",
                        "finished",
                    ] {
                        summary.set_item(k, job.call_method1("get", (k,))?)?;
                    }
                }
            }
            if summary.is_empty() {
                monitor.set_item(field, py.None())?;
            } else {
                monitor.set_item(field, summary)?;
            }
        }
        let raw = row.get_item(1)?;
        let binding = if raw.is_none() {
            None
        } else {
            Some(loads.call1((raw,))?)
        }
        .filter(|v| !v.is_none());
        let ids = PyList::empty(py);
        let mut count = 0;
        for channel in channels.iter() {
            let id = channel.get_item("id")?;
            let included = match &binding {
                Some(binding) => binding.contains(&id)?,
                None => notification_legacy_route(&channel, &monitor.get_item("id")?)?,
            };
            if included {
                ids.append(id)?;
                if channel.get_item("enabled")?.is_truthy()?
                    && (binding.is_some()
                        || monitor
                            .get_item("plan")?
                            .call_method1("get", ("live", true))?
                            .is_truthy()?
                        || !channel.get_item("confirmation")?.eq("preview")?)
                {
                    count += 1;
                }
            }
        }
        monitor.set_item("push_channel_ids", ids)?;
        monitor.set_item("push_channels", count)?;
        result.append(monitor)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn scan_monitor_views<'py>(
    db: &Bound<'py, PyAny>,
    ident: &Bound<'py, PyAny>,
    clock: &Bound<'py, PyAny>,
    schedule: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = db.py();
    let rows = notification_monitor_routes(db, (!ident.is_none()).then_some(ident))?;
    let mut workspace = PyDict::new(py).into_any();
    for row in rows.iter() {
        if !row.call_method1("get", ("enabled",))?.is_truthy()? {
            continue;
        }
        let scope = row
            .get_item("plan")?
            .call_method1("get", ("scope", &workspace))?;
        let kind = scope.call_method1("get", ("kind",))?;
        if !scope.call_method1("get", ("market",))?.is_truthy()?
            && !kind.eq("symbols")?
            && !kind.eq("members")?
        {
            let saved = db
                .call_method1(
                    "execute",
                    ("SELECT value FROM settings WHERE key='workspace'",),
                )?
                .call_method0("fetchone")?;
            if !saved.is_none() {
                workspace = py
                    .import("json")?
                    .call_method1("loads", (saved.get_item(0)?,))?;
            }
            break;
        }
    }
    let now = clock.call0()?;
    for row in rows.iter() {
        let normalized = monitor_settings::normalize_validity(
            py,
            &row.call_method1("get", ("validity",))?,
            None,
        )?;
        row.set_item("validity", normalized)?;
        let status = monitor_settings::validity_status(&row, &now)?;
        row.set_item("validity_status", status)?;
        if status != "active" {
            monitor_settings::stop_monitor(row.downcast::<PyDict>()?)?;
        }
        row.set_item("schedule_state", schedule.call1((&row, &now, &workspace))?)?;
    }
    Ok(rows)
}

/// Only expose the current feed's cached day classifications to the listener.
/// Missing entries remain pending. Never refresh a calendar while listing monitors.
#[pyfunction]
pub fn scan_cached_days<'py>(
    service: &Bound<'py, PyAny>,
    // The listener sends JSON pairs. PyO3 tuple extraction rejects decoded lists.
    keys: Vec<[String; 2]>,
    now: f64,
) -> PyResult<Bound<'py, PyList>> {
    let py = service.py();
    let cache = service.getattr("session_calendars")?;
    let feed = service.call_method0("feed_identity")?;
    let result = PyList::empty(py);
    for [market, day] in keys {
        let entry = cache.call_method1("get", ((market, &feed, &day),))?;
        if entry.is_none() || entry.get_item(0)?.le(now)? || entry.get_item(1)?.is_none() {
            result.append(py.None())?;
        } else {
            let kind = entry.get_item(1)?.call_method1("get", (day,))?;
            if kind.is_truthy()? {
                result.append(kind)?
            } else {
                result.append("")?
            }
        }
    }
    Ok(result)
}
