//! Restore the target list of an interrupted run and freeze watchlist membership at execution.
use crate::session_compat::{monitor_scope_markets, monitor_symbol_market};
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PySet},
};
type Obj<'py> = Bound<'py, PyAny>;

pub(crate) fn markets<'py>(targets: &Obj<'py>) -> PyResult<Bound<'py, PySet>> {
    let result = PySet::empty(targets.py())?;
    for target in targets.try_iter()? {
        result.add(monitor_symbol_market(&target?.get_item("symbol")?)?)?;
    }
    Ok(result)
}

#[pyfunction]
pub fn scan_candidate_markets<'py>(
    targets: &Obj<'py>,
    scope: &Obj<'py>,
    zones: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    if targets.is_truthy()? {
        Ok(markets(targets)?.into_any())
    } else {
        monitor_scope_markets(scope, zones)
    }
}

#[pyfunction]
pub fn scan_recover_targets(targets: &Bound<'_, PyList>, job: &Obj<'_>) -> PyResult<()> {
    let results = job.get_item("results")?;
    if !results.is_truthy()? {
        return Ok(());
    }
    let py = targets.py();
    let known = PySet::empty(py)?;
    for target in targets.iter() {
        known.add(target.get_item("symbol")?)?;
    }
    for result in results.try_iter()? {
        let result = result?;
        let symbol = result.get_item("symbol")?;
        if known.contains(&symbol)? {
            continue;
        }
        let target = PyDict::new(py);
        for key in ["symbol", "name", "groups"] {
            if result.contains(key)? {
                target.set_item(key, result.get_item(key)?)?;
            }
        }
        targets.append(target)?;
        known.add(symbol)?;
    }
    job.set_item("scope_recovered", true)
}

#[pyfunction]
pub fn scan_eligible_targets<'py>(
    job: &Obj<'py>,
    targets: &Obj<'py>,
    scope: &Obj<'py>,
    eligible: &Bound<'py, PySet>,
    zones: &Obj<'py>,
) -> PyResult<Bound<'py, PyList>> {
    let py = job.py();
    let covered = markets(targets)?;
    if scope.call_method1("get", ("kind",))?.eq("members")? {
        covered.call_method1("update", (monitor_scope_markets(scope, zones)?,))?;
    }
    let excluded = covered.call_method1("difference", (eligible,))?;
    job.set_item(
        "excluded_markets",
        py.import("builtins")?.call_method1("sorted", (excluded,))?,
    )?;
    let selected = PyList::empty(py);
    for target in targets.try_iter()? {
        let target = target?;
        if eligible.contains(monitor_symbol_market(&target.get_item("symbol")?)?)? {
            selected.append(target)?;
        }
    }
    Ok(selected)
}

fn freeze_changes<'py>(
    current: &Obj<'py>,
    monitor: &Obj<'py>,
    job: &Obj<'py>,
    scope: &Obj<'py>,
    targets: &Obj<'py>,
    boards: &Obj<'py>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    if current.get_item("follow_watchlists")?.is_truthy()?
        || !current.get_item("plan")?.eq(monitor.get_item("plan")?)?
        || !current
            .call_method1("get", ("activated_at",))?
            .eq(monitor.call_method1("get", ("activated_at",))?)?
    {
        return Ok(None);
    }
    let changes = PyDict::new(current.py());
    let complete = boards.is_none() || {
        let mut complete = true;
        for code in scope.get_item("symbols")?.try_iter()? {
            if !boards.contains(code?)? {
                complete = false;
                break;
            }
        }
        complete
    };
    if complete {
        changes.set_item("targets", targets)?;
        changes.set_item("frozen_boards", current.py().None())?;
        changes.set_item(
            "scope_snapshot",
            job.call_method1("get", ("scope_snapshot",))?,
        )?;
    } else {
        changes.set_item("targets", current.call_method1("get", ("targets",))?)?;
        changes.set_item("frozen_boards", boards)?;
        changes.set_item(
            "scope_snapshot",
            current.call_method1("get", ("scope_snapshot",))?,
        )?;
    }
    Ok(Some(changes))
}

#[pyfunction]
pub fn scan_freeze_targets(
    db: &Obj<'_>,
    monitor: &Obj<'_>,
    job: &Obj<'_>,
    scope: &Obj<'_>,
    targets: &Obj<'_>,
    boards: &Obj<'_>,
    dump: &Obj<'_>,
    clock: &Obj<'_>,
) -> PyResult<()> {
    let id = monitor.get_item("id")?;
    if !db.getattr("in_transaction")?.is_truthy()? {
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    }
    let row = db
        .call_method1(
            "execute",
            ("SELECT payload FROM scan_monitors WHERE id=?", (&id,)),
        )?
        .call_method0("fetchone")?;
    if row.is_none() {
        return Err(pyo3::exceptions::PyKeyError::new_err(id.unbind()));
    }
    let current = db
        .py()
        .import("json")?
        .call_method1("loads", (row.get_item(0)?,))?;
    if let Some(changes) = freeze_changes(&current, monitor, job, scope, targets, boards)? {
        db.call_method1("execute", ("UPDATE scan_monitors SET payload=json_patch(payload,?),updated=? WHERE id=? AND json_extract(payload,'$.activated_at')=? AND NOT json_extract(payload,'$.follow_watchlists')", (dump.call1((changes,))?,clock.call0()?,id,monitor.get_item("activated_at")?)))?;
    }
    Ok(())
}
