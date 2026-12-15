//! An account snapshot and every execution in a batch use one caller-owned
//! transaction. Do not advance an archive cursor on a partially valid batch.
use crate::{
    ledger_embedded::{ledger_new_fill, snapshot, write_revision},
    ledger_input::ledger_trade_fields,
    ledger_records::ledger_write_fill,
    settings::http_error,
};
use nas_market_storage::{ledger_archive as sql, ledger_fills};
use pyo3::{prelude::*, types::PyDict};

type Obj<'py> = Bound<'py, PyAny>;

#[pyfunction]
pub fn ledger_embedded_positions<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    market: &str,
    account: &Obj<'py>,
    at: &Obj<'py>,
    complete: bool,
    source: &Obj<'py>,
    rows: &Bound<'py, PyDict>,
    fingerprint: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let conflict = |msg| http_error(py, 409, Some(msg));
    let loads = host.getattr("json")?.getattr("loads")?;
    let dump = host.getattr("dump")?;
    if !fingerprint.is_none() {
        let row = db
            .call_method1("execute", (sql::RECEIPT, (market, account, fingerprint)))?
            .call_method0("fetchone")?;
        if !row.is_none() {
            let old = loads.call1((row.get_item(0)?,))?;
            old.set_item("status", "already_imported")?;
            return Ok(old);
        }
    }
    let previous = db
        .call_method1("execute", (sql::ACCOUNT, (market, account)))?
        .call_method0("fetchone")?;
    let result = PyDict::new(py);
    let mut same_complete = false;
    if !previous.is_none() {
        let stamp = previous.get_item(0)?;
        if stamp.gt(at)? {
            if fingerprint.is_none() {
                result.set_item("status", "older_snapshot")?;
                result.set_item("as_of", stamp)?;
                return Ok(result.into_any());
            }
            return Err(conflict("该账户已有更新的持仓记录，请核对截图时间"));
        }
        if stamp.eq(at)? {
            same_complete = previous.get_item(1)?.is_truthy()?;
            let known = PyDict::new(py);
            for record in db
                .call_method1("execute", (sql::POSITIONS, (market, account, at)))?
                .try_iter()?
            {
                let record = record?;
                known.set_item(record.get_item(0)?, loads.call1((record.get_item(1)?,))?)?;
            }
            for (key, value) in rows.iter() {
                let changed = match known.get_item(key)? {
                    Some(old) => old.ne(value)?,
                    None => same_complete && value.get_item("qty")?.is_truthy()?,
                };
                if changed {
                    return Err(conflict("相同时间的持仓记录存在差异，请核对"));
                }
            }
            if complete {
                for (code, value) in known.iter() {
                    if !rows.contains(code)? && value.get_item("qty")?.is_truthy()? {
                        return Err(conflict("同一时刻的完整与局部记录不一致"));
                    }
                }
            }
        }
    }
    if complete {
        db.call_method1("execute", (sql::CLEAR, (market, account)))?;
    }
    for (code, row) in rows.iter() {
        // Zero quantities still participate in same-time conflict detection.
        db.call_method1(
            "execute",
            (
                sql::PUT_POSITION,
                (
                    market,
                    account,
                    code,
                    row.get_item("symbol")?,
                    at,
                    dump.call1((row,))?,
                ),
            ),
        )?;
    }
    let complete = complete || same_complete;
    db.call_method1(
        "execute",
        (sql::PUT_ACCOUNT, (market, account, at, complete, source)),
    )?;
    result.set_item("status", "ok")?;
    result.set_item("account", account)?;
    result.set_item("as_of", at)?;
    result.set_item("complete", complete)?;
    result.set_item("rows", rows.len())?;
    if !fingerprint.is_none() {
        db.call_method1(
            "execute",
            (
                sql::PUT_RECEIPT,
                (market, account, fingerprint, dump.call1((&result,))?),
            ),
        )?;
    }
    Ok(result.into_any())
}

#[pyfunction]
pub fn ledger_embedded_executions<'py>(
    host: &Obj<'py>,
    db: &Obj<'py>,
    account: &Obj<'py>,
    source: &Obj<'py>,
    positions: &Obj<'py>,
    fills: &Obj<'py>,
    allocate: &Obj<'py>,
) -> PyResult<Obj<'py>> {
    let py = db.py();
    let none = py.None().into_bound(py);
    let loads = host.getattr("json")?.getattr("loads")?;
    let mut inserted = 0usize;
    let mut updated = 0usize;
    let mut unchanged = 0usize;
    for raw in fills.try_iter()? {
        let (id, status, broker) = crate::ledger_batch::classify(host, &raw?)?;
        let cancelled = status == "CANCELLED";
        if cancelled {
            db.call_method1("execute", (sql::CANCEL, (account, &id)))?;
        } else if !db
            .call_method1("execute", (ledger_fills::CANCELLED, (account, &id)))?
            .call_method0("fetchone")?
            .is_none()
        {
            unchanged += 1;
            continue;
        }
        let row = db
            .call_method1("execute", (sql::BROKER_FILL, (account, &id)))?
            .call_method0("fetchone")?;
        if row.is_none() {
            if cancelled {
                unchanged += 1;
                continue;
            }
            let fields = ledger_trade_fields(&broker, host)?;
            let mut plan = none.clone();
            if status == "OK" {
                let args = (
                    fields.get_item("symbol")?,
                    fields.get_item("kind")?,
                    fields.get_item("side")?,
                    fields.get_item("at")?,
                    account,
                );
                let found = db
                    .call_method1("execute", (sql::MATCH_PLAN, args))?
                    .call_method0("fetchone")?;
                if !found.is_none() {
                    plan = found.get_item(0)?;
                }
            }
            let item = ledger_new_fill(
                host, db, "US", account, &fields, source, &id, &plan, allocate,
            )?;
            if status != "OK" {
                item.set_item("broker_status", status)?;
                ledger_write_fill(db, &item, &host.getattr("dump")?)?;
            }
            inserted += 1;
            continue;
        }
        let old = loads.call1((row.get_item(0)?,))?;
        if status == "OK" && old.get_item("broker_status")?.eq("CHANGED")? {
            unchanged += 1;
            continue;
        }
        let item = old.call_method0("copy")?;
        if !cancelled {
            item.call_method1("update", (ledger_trade_fields(&broker, host)?,))?;
        }
        item.set_item("broker_status", status)?;
        item.set_item("source", source)?;
        if old.eq(&item)? {
            unchanged += 1;
            continue;
        }
        let plan = old.get_item("plan_id")?;
        if plan.is_truthy()? {
            match snapshot(db, "US", &plan, &item, true) {
                Ok(record) => item.set_item("plan_snapshot", record)?,
                Err(e) if e.is_instance(py, &host.getattr("HTTPException")?) => {
                    item.set_item("plan_id", &none)?;
                    item.set_item("plan_snapshot", &none)?;
                }
                Err(e) => return Err(e),
            }
        }
        write_revision(host, db, &item)?;
        updated += 1;
    }
    let result = PyDict::new(py);
    result.set_item("inserted", inserted)?;
    result.set_item("updated", updated)?;
    result.set_item("unchanged", unchanged)?;
    result.set_item("positions", positions)?;
    result.set_item("status", "ok")?;
    Ok(result.into_any())
}
