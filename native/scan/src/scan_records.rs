//! Use the caller's SQLite transaction for embedded databases and custom adapters.
use crate::scan_audit::{scan_hydrate_job, scan_job_summary_row};
use nas_market_storage::{jobs, scan_submit as store};
use pyo3::{
    exceptions::{PyKeyError, PyValueError},
    prelude::*,
    types::{PyDict, PyList},
};
type Obj<'py> = Bound<'py, PyAny>;

fn missing(id: &Obj<'_>) -> PyErr {
    PyKeyError::new_err(id.clone().unbind())
}

#[pyfunction]
pub fn scan_read_job<'py>(db: &Obj<'py>, id: &Obj<'py>) -> PyResult<Obj<'py>> {
    let row = db
        .call_method1("execute", (jobs::CHECKPOINT, (id,)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Err(missing(id));
    }
    let rows = db.call_method1("execute", (jobs::PENDING, (id,)))?;
    let pending = PyList::empty(db.py());
    for result in rows.try_iter()? {
        pending.append(result?.get_item(0)?)?;
    }
    scan_hydrate_job(&row.get_item(0)?, &row.get_item(1)?, pending.as_any())
}

fn record_queries(kind: &str) -> PyResult<(&'static str, &'static str)> {
    match kind {
        "plans" => Ok((
            "SELECT payload FROM scan_plans WHERE id=?",
            "SELECT payload FROM scan_plans ORDER BY updated DESC",
        )),
        "monitors" => Ok((
            store::MONITOR,
            "SELECT payload FROM scan_monitors ORDER BY updated DESC",
        )),
        _ => Err(PyValueError::new_err("未知扫描记录类型")),
    }
}

#[pyfunction]
pub fn scan_get_record<'py>(db: &Obj<'py>, kind: &str, id: &Obj<'py>) -> PyResult<Obj<'py>> {
    if kind == "jobs" {
        db.call_method1("execute", ("BEGIN",))?;
        return scan_read_job(db, id);
    }
    let row = db
        .call_method1("execute", (record_queries(kind)?.0, (id,)))?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Err(missing(id));
    }
    db.py()
        .import("json")?
        .call_method1("loads", (row.get_item(0)?,))
}

#[pyfunction]
pub fn scan_list_records<'py>(db: &Obj<'py>, kind: &str) -> PyResult<Bound<'py, PyList>> {
    let sql = if kind == "jobs" {
        db.call_method1("execute", ("BEGIN",))?;
        "SELECT id FROM scan_job_history ORDER BY json_extract(payload,'$.updated') DESC"
    } else {
        record_queries(kind)?.1
    };
    let loads = db.py().import("json")?.getattr("loads")?;
    let values = PyList::empty(db.py());
    for row in db.call_method1("execute", (sql,))?.try_iter()? {
        let item = row?.get_item(0)?;
        values.append(if kind == "jobs" {
            scan_read_job(db, &item)?
        } else {
            loads.call1((item,))?
        })?;
    }
    Ok(values)
}

#[pyfunction]
pub fn scan_monitor_deleted(db: &Obj<'_>, id: &Obj<'_>) -> PyResult<bool> {
    Ok(!db
        .call_method1("execute", (store::DELETED, (id,)))?
        .call_method0("fetchone")?
        .is_none())
}

fn deleted_for_write(db: &Obj<'_>, id: &Obj<'_>) -> PyResult<bool> {
    if !id.is_truthy()? {
        return Ok(false);
    }
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    scan_monitor_deleted(db, id)
}

#[pyfunction]
pub fn scan_store_summary<'py>(
    db: &Obj<'py>,
    job: &Bound<'py, PyDict>,
    clock: &Obj<'py>,
    dump: &Obj<'py>,
) -> PyResult<()> {
    let row = scan_job_summary_row(job, clock, dump)?;
    db.call_method1("execute", (store::HISTORY, row))?;
    Ok(())
}

#[pyfunction]
pub fn scan_put_record<'py>(
    db: &Obj<'py>,
    kind: &str,
    value: &Obj<'py>,
    clock: &Obj<'py>,
    dump: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let id = value.get_item("id")?;
    match kind {
        "jobs" => {
            if deleted_for_write(db, &value.call_method1("get", ("monitor_id",))?)? {
                return scan_read_job(db, &id);
            }
            db.call_method1(
                "execute",
                (
                    jobs::UPSERT,
                    (&id, dump.call1((value,))?, value.get_item("updated")?),
                ),
            )?;
            db.call_method1("execute", (jobs::CLEAR, (id,)))?;
            scan_store_summary(db, value.downcast()?, clock, dump)?;
        }
        "monitors" => {
            if deleted_for_write(db, &id)? {
                return Err(missing(&id));
            }
            db.call_method1(
                "execute",
                (
                    "INSERT OR REPLACE INTO scan_monitors VALUES(?,?,?)",
                    (id, dump.call1((value,))?, value.get_item("updated")?),
                ),
            )?;
        }
        "plans" => {
            db.call_method1(
                "execute",
                (
                    "INSERT OR REPLACE INTO scan_plans VALUES(?,?,?,?)",
                    (
                        id,
                        value.get_item("version")?,
                        dump.call1((value,))?,
                        value.get_item("updated")?,
                    ),
                ),
            )?;
        }
        _ => return Err(PyValueError::new_err("未知扫描记录类型")),
    }
    Ok(value.clone())
}

#[pyfunction]
pub fn scan_progress<'py>(job: &Obj<'py>, clock: &Obj<'py>) -> PyResult<Bound<'py, PyDict>> {
    job.set_item("updated", clock.call0()?)?;
    let progress = PyDict::new(job.py());
    for key in jobs::PROGRESS_FIELDS {
        progress.set_item(key, job.get_item(key)?)?;
    }
    progress.set_item("failure_count", job.get_item("failures")?.len()?)?;
    Ok(progress)
}

#[pyfunction]
pub fn scan_write_progress<'py>(
    db: &Obj<'py>,
    job: &Obj<'py>,
    result: &Obj<'py>,
    progress: &Obj<'py>,
    dump: &Obj<'py>,
) -> PyResult<()> {
    if deleted_for_write(db, &job.call_method1("get", ("monitor_id",))?)? {
        return Ok(());
    }
    let id = job.get_item("id")?;
    if !result.is_none() {
        db.call_method1(
            "execute",
            (
                jobs::APPEND,
                (&id, job.get_item("done")?, dump.call1((result,))?),
            ),
        )?;
    }
    db.call_method1("execute", (jobs::PATCH, (dump.call1((progress,))?, id)))?;
    Ok(())
}
