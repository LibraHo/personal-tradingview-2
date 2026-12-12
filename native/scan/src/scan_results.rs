//! Scan history and plan results for embedded clients. Keep the caller's DB
//! connection so history, queue ranks and delivery totals see one snapshot.
use crate::python_db::with_connection;
use nas_market_storage::jobs::{delivery_counts, history_page, LATEST_PLAN_JOB, QUEUED_IDS};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};

type Obj<'py> = Bound<'py, PyAny>;

fn cursor_values<'py>(cursor: &Obj<'py>) -> PyResult<(f64, Obj<'py>)> {
    let invalid = || PyValueError::new_err("任务历史游标无效");
    let parts = cursor
        .call_method1("rsplit", (":", 1))
        .map_err(|_| invalid())?;
    if parts.len()? != 2 {
        return Err(invalid());
    }
    let stamp: f64 = cursor
        .py()
        .import("builtins")?
        .call_method1("float", (parts.get_item(0)?,))
        .map_err(|_| invalid())?
        .extract()?;
    let id = parts.get_item(1)?;
    if !stamp.is_finite() || stamp < 0. || !(1..=128).contains(&id.len()?) {
        return Err(invalid());
    }
    Ok((stamp, id))
}

fn attach_counts(db: &Obj<'_>, counts: &Bound<'_, PyDict>) -> PyResult<()> {
    if counts.is_empty() {
        return Ok(());
    }
    let outbox = db
        .call_method1(
            "execute",
            ("SELECT 1 FROM sqlite_master WHERE name='notification_outbox'",),
        )?
        .call_method0("fetchone")?
        .is_truthy()?;
    let ids = db
        .py()
        .import("json")?
        .call_method1("dumps", (counts.keys(),))?;
    let query = db.call_method1("execute", (delivery_counts(outbox), (ids,)))?;
    for row in query.try_iter()? {
        let row = row?;
        counts
            .as_any()
            .get_item(row.get_item(0)?)?
            .set_item(row.get_item(1)?, row.get_item(2)?)?;
    }
    Ok(())
}

#[pyfunction]
pub fn scan_job_summaries<'py>(
    service: &Obj<'py>,
    filters: [Py<PyAny>; 4],
    limit: &Obj<'py>,
    cursor: &Obj<'py>,
    mixed: bool,
) -> PyResult<Bound<'py, PyList>> {
    let py = service.py();
    let params = PyList::empty(py);
    let mut enabled = [false; 4];
    for (slot, value) in enabled.iter_mut().zip(filters) {
        *slot = value.bind(py).is_truthy()?;
        if *slot {
            params.append(value)?;
        }
    }
    let paging = cursor.is_truthy()?;
    if paging {
        let (stamp, id) = cursor_values(cursor)?;
        params.append(stamp)?;
        params.append(stamp)?;
        params.append(id)?;
    }
    params.append(limit)?;
    let query = history_page(enabled, mixed, paging);
    let loads = py.import("json")?.getattr("loads")?;
    let positions = PyDict::new(py);
    let rows = with_connection(&service.getattr("db")?, |db| {
        db.call_method1("execute", ("BEGIN",))?;
        let counts = PyDict::new(py);
        let mut rows = Vec::new();
        for record in db.call_method1("execute", (query, params))?.try_iter()? {
            let row = loads.call1((record?.get_item(0)?,))?;
            if row
                .call_method1("get", ("push_audit_version",))?
                .is_truthy()?
            {
                let totals = PyDict::new(py);
                counts.set_item(row.get_item("id")?, &totals)?;
                row.set_item("push_counts", totals)?;
            }
            rows.push(row);
        }
        attach_counts(db, &counts)?;
        for (index, row) in db
            .call_method1("execute", (QUEUED_IDS,))?
            .try_iter()?
            .enumerate()
        {
            positions.set_item(row?.get_item(0)?, index + 1)?;
        }
        Ok(rows)
    })?;
    let views = PyList::empty(py);
    let kwargs = PyDict::new(py);
    kwargs.set_item("queue_positions", positions)?;
    for row in rows {
        views.append(service.call_method("job_view", (row,), Some(&kwargs))?)?;
    }
    Ok(views)
}

#[pyfunction]
pub fn scan_plan_results<'py>(
    service: &Obj<'py>,
    plan: &Obj<'py>,
    max_age: &Obj<'py>,
    clock: &Obj<'py>,
) -> PyResult<Bound<'py, PyDict>> {
    let py = plan.py();
    let fingerprint = service.call_method1("fingerprint", (plan,))?;
    let id = plan.get_item("id")?;
    let version = plan.call_method1("get", ("version",))?;
    let row = with_connection(&service.getattr("db")?, |db| {
        let params = PyTuple::new(
            py,
            [
                fingerprint,
                id.clone(),
                version.clone(),
                service.call_method0("feed_identity")?,
                service.call_method1("timing_version", (plan,))?,
            ],
        )?;
        db.call_method1("execute", (LATEST_PLAN_JOB, params))?
            .call_method0("fetchone")
    })?;
    if row.is_none() {
        let out = PyDict::new(py);
        out.set_item("status", "not_started")?;
        out.set_item("ready", false)?;
        out.set_item("fresh", false)?;
        out.set_item("job_id", py.None())?;
        out.set_item("plan_id", id)?;
        out.set_item("plan_version", version)?;
        out.set_item("retry_after_seconds", py.None())?;
        return Ok(out);
    }
    let job = service.call_method1("job_view", (row.get_item(0)?,))?;
    let out = job.downcast::<PyDict>()?.copy()?;
    let builtins = py.import("builtins")?;
    let finished = job.call_method1("get", ("finished",))?;
    let age = if finished.is_truthy()? {
        builtins.call_method1("max", (0, clock.call0()?.sub(finished)?))?
    } else {
        py.None().into_bound(py)
    };
    let complete = job.get_item("status")?.eq("completed")?;
    let fresh = complete
        && job
            .call_method1("get", ("reuse_before", 0))?
            .gt(clock.call0()?)?
        && !age.is_none()
        && age.le(max_age)?;
    out.set_item("fresh", fresh)?;
    if age.is_none() {
        out.set_item("age_seconds", py.None())?;
    } else {
        out.set_item("age_seconds", builtins.call_method1("round", (age,))?)?;
    }
    let matches = PyList::empty(py);
    for value in job
        .call_method1("get", ("results", PyList::empty(py)))?
        .try_iter()?
    {
        let value = value?;
        if value.call_method1("get", ("status",))?.eq("matched")? {
            matches.append(value)?;
        }
    }
    out.set_item("results", matches)?;
    out.set_item(
        "result_complete",
        complete
            && !job
                .call_method1("get", ("excluded_markets",))?
                .is_truthy()?
            && job.get_item("done")?.eq(job.get_item("total")?)?,
    )?;
    out.set_item("requested_plan_id", id)?;
    out.set_item("requested_plan_version", version)?;
    Ok(out)
}
