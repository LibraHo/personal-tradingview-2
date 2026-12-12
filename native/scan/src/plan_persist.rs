//! Store bars from one scheduled plan version. Keep the old JSON codec so that
//! historical byte-encoded rows and the decimal rendering match stored records.
use crate::{
    history::bind_sqlite,
    history_write::sqlite_error,
    plan_journal::{plan_enabled, plan_persist_db},
    python_db::with_connection,
};
use nas_market_storage::ledger_plans::{store_observations, ObservedBar};
use nas_market_storage::SqlValue;
use pyo3::{
    prelude::*,
    types::{PyBytes, PyInt, PyList},
};
use std::path::PathBuf;

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn tracker_enabled<'py>(ledger: &Obj<'py>, connect: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    with_connection(connect, |db| {
        ledger.call_method1("schema", (db,))?;
        if !db.getattr("in_transaction")?.is_truthy()? {
            db.call_method1("execute", ("BEGIN",))?;
        }
        plan_enabled(db, &ledger.getattr("plan_record")?)
    })
}

#[pyfunction]
pub fn tracker_persist<'py>(
    host: &Obj<'py>,
    connect: &Obj<'py>,
    market: &str,
    plan: &Obj<'py>,
    rows: &Obj<'py>,
    calendar: &Obj<'py>,
    now: &Obj<'py>,
    database_path: &Obj<'py>,
) -> PyResult<()> {
    if !rows.is_truthy()? {
        return Ok(());
    }
    let id = plan.get_item("id")?;
    let ledger = host.getattr("ledger")?;
    with_connection(connect, |db| {
        ledger.call_method1("schema", (db,))?;
        let path = if database_path.is_truthy()? {
            ledger.call_method1("storage_path", (db, database_path.call0()?))?
        } else {
            db.py().None().into_bound(db.py())
        };
        let revision = plan.get_item("revision")?;
        let session = host.getattr("session")?;
        let dump = ledger.getattr("dump")?;
        if !path.is_none()
            && rows.is_exact_instance_of::<PyList>()
            && revision.is_exact_instance_of::<PyInt>()
            && revision.extract::<i64>().is_ok()
        {
            let handled = host.call_method1(
                "plan_persist",
                (
                    path,
                    market,
                    &id,
                    &revision,
                    rows,
                    now,
                    calendar,
                    &session,
                    &dump,
                    host.getattr("json")?.getattr("loads")?,
                    host.getattr("summarize")?,
                    db.py()
                        .import("app.native_cache")?
                        .getattr("database_error")?,
                ),
            )?;
            // A stale revision is final too. Only an explicitly rolled-back
            // legacy decode may be replayed on the original SQLite connection.
            if handled.is_truthy()? {
                return Ok(());
            }
        }
        plan_persist_db(
            db,
            market,
            &id.extract::<String>()?,
            &revision,
            rows,
            now,
            calendar,
            &session,
            &dump,
        )
    })
}

#[pyfunction]
#[pyo3(signature=(path,market,id,revision,rows,now,calendar,session,dump,loads,summary,error))]
pub fn plan_persist(
    py: Python<'_>,
    path: PathBuf,
    market: &str,
    id: &str,
    revision: i64,
    rows: Py<PyList>,
    now: f64,
    calendar: Py<PyAny>,
    session: Py<PyAny>,
    dump: Py<PyAny>,
    loads: Py<PyAny>,
    summary: Py<PyAny>,
    error: &Bound<'_, PyAny>,
) -> PyResult<bool> {
    bind_sqlite(py)?;
    let count = rows.bind(py).len();
    py.allow_threads(|| {
        let bars = (0..count).map(|index| {
            Python::with_gil(|py| {
                let row = rows.bind(py).get_item(index)?;
                let end = row.get_item("close_time")?.extract()?;
                let day = row.get_item("day")?.extract()?;
                let value = row.get_item("next_retry")?;
                let retry = if !value.is_truthy()? {
                    SqlValue::Integer(0)
                } else if value.is_instance_of::<PyInt>() {
                    SqlValue::Integer(value.extract()?)
                } else {
                    SqlValue::Real(value.extract()?)
                };
                Ok(ObservedBar {
                    end,
                    day,
                    retry,
                    value: dump.bind(py).call1((row,))?.extract()?,
                })
            })
        });
        store_observations(
            &path,
            market,
            id,
            revision,
            bars,
            |day| {
                Python::with_gil(|py| {
                    let kind = calendar.bind(py).get_item(day)?;
                    let end = session
                        .bind(py)
                        .call1((market, day, kind))?
                        .get_item(1)?
                        .extract::<f64>()?;
                    Ok(!(now < end))
                })
            },
            |values| {
                Python::with_gil(|py| {
                    let history = PyList::empty(py);
                    for value in values {
                        let raw = match value {
                            SqlValue::Text(t) => t.into_pyobject(py)?.into_any(),
                            SqlValue::Blob(b) => PyBytes::new(py, &b).into_any(),
                            SqlValue::Integer(x) => x.into_pyobject(py)?.into_any(),
                            SqlValue::Real(x) => x.into_pyobject(py)?.into_any(),
                            SqlValue::Null => py.None().into_bound(py),
                        };
                        history.append(loads.bind(py).call1((raw,))?)?;
                    }
                    for row in history.iter() {
                        let period = row.get_item("period")?;
                        if !period.eq("1w")? && !period.eq("1mo")? {
                            let result = summary.bind(py).call1((&history,))?;
                            return Ok(Some(dump.bind(py).call1((result,))?.extract()?));
                        }
                    }
                    Ok(None)
                })
            },
        )
    })
    .map_err(|e| sqlite_error(error, e))?
}
