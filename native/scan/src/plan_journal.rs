//! Journal updates for the scheduled plan observer, always within the caller's
//! SQLite transaction. Day backfills and intraday bars have different revision guards.
use crate::{plan_daily_review::plan_merge_daily, plan_observation::plan_summary};
use nas_market_storage::ledger_plans::{OBSERVATION_REVISION, READ_DAY_BARS, WRITE_BAR, WRITE_DAY};
use pyo3::{
    prelude::*,
    types::{PyList, PySet},
};
use std::collections::BTreeSet;

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn plan_enabled<'py>(db: &Obj<'py>, record: &Obj<'py>) -> PyResult<Bound<'py, PyList>> {
    let plans = PyList::empty(db.py());
    let rows = db.call_method1("execute", ("SELECT market,id FROM ledger_plans p WHERE
        revision=(SELECT max(revision) FROM ledger_plans WHERE id=p.id AND market=p.market)
        AND json_extract(value,'$.status')='active' AND json_extract(value,'$.details.tracking_period') IS NOT NULL",))?;
    for row in rows.try_iter()? {
        let row = row?;
        let market = row.get_item(0)?;
        let plan = record.call1((db, &market, row.get_item(1)?))?;
        plans.append((market, plan))?;
    }
    Ok(plans)
}

#[pyfunction]
pub fn plan_complete_days<'py>(
    db: &Obj<'py>,
    market: &str,
    id: &str,
) -> PyResult<Bound<'py, PySet>> {
    let days = PySet::empty(db.py())?;
    let rows = db.call_method1("execute", ("SELECT day FROM ledger_plan_daily WHERE market=? AND id=?
        AND (json_extract(value,'$.dynamic')=0 OR
        (json_extract(value,'$.close_stop') IS NOT NULL AND (json_extract(value,'$.open_stop') IS NOT NULL OR json_extract(value,'$.full_session')=0)))",
        (market,id)))?;
    for row in rows.try_iter()? {
        days.add(row?.get_item(0)?)?;
    }
    Ok(days)
}

#[pyfunction]
pub fn plan_prior_day<'py>(
    db: &Obj<'py>,
    market: &str,
    id: &str,
    day: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let prior = db
        .call_method1(
            "execute",
            (
                "SELECT value FROM ledger_plan_daily WHERE market=? AND id=? AND day=?",
                (market, id, day),
            ),
        )?
        .call_method0("fetchone")?;
    if prior.is_none() {
        Ok(prior)
    } else {
        db.py()
            .import("json")?
            .call_method1("loads", (prior.get_item(0)?,))
    }
}

#[pyfunction]
pub fn plan_store_day(
    db: &Obj<'_>,
    market: &str,
    id: &str,
    record: &Obj<'_>,
    revision: &Obj<'_>,
    dump: &Obj<'_>,
) -> PyResult<()> {
    let found = db
        .call_method1(
            "execute",
            (
                "SELECT 1 FROM ledger_plans WHERE market=? AND id=? AND revision=?",
                (market, id, revision),
            ),
        )?
        .call_method0("fetchone")?;
    if !found.is_none() {
        let day = record.get_item("day")?;
        let prior = plan_prior_day(db, market, id, &day)?;
        if !prior.is_none() {
            plan_merge_daily(record, &prior)?;
        }
        db.call_method1(
            "execute",
            (WRITE_DAY, (market, id, day, dump.call1((record,))?)),
        )?;
    }
    Ok(())
}

#[pyfunction]
pub fn plan_report(
    db: &Obj<'_>,
    market: &str,
    id: &str,
    expected: &Obj<'_>,
    error: &Obj<'_>,
    now: &Obj<'_>,
) -> PyResult<()> {
    let found = db
        .call_method1(
            "execute",
            (
                "SELECT 1 FROM ledger_plans WHERE market=? AND id=?",
                (market, id),
            ),
        )?
        .call_method0("fetchone")?;
    if !found.is_none() {
        db.call_method1(
            "execute",
            (
                "INSERT OR REPLACE INTO ledger_plan_daily_status VALUES(?,?,?,?,?)",
                (market, id, expected, now.call0()?, error),
            ),
        )?;
    }
    Ok(())
}

#[pyfunction]
pub fn plan_persist_db(
    db: &Obj<'_>,
    market: &str,
    id: &str,
    revision: &Obj<'_>,
    rows: &Obj<'_>,
    now: &Obj<'_>,
    calendar: &Obj<'_>,
    session: &Obj<'_>,
    dump: &Obj<'_>,
) -> PyResult<()> {
    if !db.getattr("in_transaction")?.is_truthy()? {
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        return store_bars(db, market, id, revision, rows, now, calendar, session, dump);
    }
    // An injected connection can already have uncommitted edits. A failed
    // observation must undo its own writes without ending that transaction.
    db.call_method1("execute", ("SAVEPOINT plan_tracking_write",))?;
    let result = store_bars(db, market, id, revision, rows, now, calendar, session, dump);
    if db.getattr("in_transaction")?.is_truthy()? {
        if result.is_err() {
            db.call_method1("execute", ("ROLLBACK TO plan_tracking_write",))?;
        }
        db.call_method1("execute", ("RELEASE plan_tracking_write",))?;
    }
    result
}

fn store_bars(
    db: &Obj<'_>,
    market: &str,
    id: &str,
    revision: &Obj<'_>,
    rows: &Obj<'_>,
    now: &Obj<'_>,
    calendar: &Obj<'_>,
    session: &Obj<'_>,
    dump: &Obj<'_>,
) -> PyResult<()> {
    let current = db
        .call_method1("execute", (OBSERVATION_REVISION, (market, id)))?
        .call_method0("fetchone")?
        .get_item(0)?;
    if current.ne(revision)? {
        return Ok(());
    }
    let py = db.py();
    let mut days = BTreeSet::<String>::new();
    for row in rows.try_iter()? {
        let row = row?;
        let end = row.get_item("close_time")?;
        let day = row.get_item("day")?;
        let mut retry = row.get_item("next_retry")?;
        if !retry.is_truthy()? {
            retry = 0i32.into_pyobject(py)?.into_any();
        }
        db.call_method1(
            "execute",
            (
                WRITE_BAR,
                (market, id, end, &day, retry, dump.call1((&row,))?),
            ),
        )?;
        days.insert(day.extract()?);
    }
    let loads = py.import("json")?.getattr("loads")?;
    for day in days {
        let hours = session.call1((market, &day, calendar.get_item(&day)?))?;
        if now.lt(hours.get_item(1)?)? {
            continue;
        }
        let values = db.call_method1("execute", (READ_DAY_BARS, (market, id, &day)))?;
        let history = PyList::empty(py);
        let mut aggregate = false;
        for row in values.try_iter()? {
            let bar = loads.call1((row?.get_item(0)?,))?;
            if !aggregate {
                let period = bar.get_item("period")?;
                aggregate = !period.eq("1w")? && !period.eq("1mo")?;
            }
            history.append(bar)?;
        }
        if aggregate {
            let summary = plan_summary(&history)?;
            db.call_method1(
                "execute",
                (WRITE_DAY, (market, id, day, dump.call1((summary,))?)),
            )?;
        }
    }
    Ok(())
}
