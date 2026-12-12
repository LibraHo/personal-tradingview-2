//! Connection factories (including in-memory SQLite) own the transaction.
//! Reuse the file worker's SQL and retry policy without reopening their database.
use crate::{
    notification_bindings::notification_subscribed, notifications::outcome,
    python_db::with_connection,
};
use nas_market_storage::notifications as sql;
use pyo3::prelude::*;

type Obj<'py> = Bound<'py, PyAny>;

fn decode<'py>(raw: &Obj<'py>) -> PyResult<Obj<'py>> {
    raw.py().import("json")?.call_method1("loads", (raw,))
}

pub(super) fn eligible(
    config: &Obj<'_>,
    event: &Obj<'_>,
    raw: &Obj<'_>,
    cursor: &Obj<'_>,
) -> PyResult<bool> {
    let routes = if raw.is_truthy()? {
        Some(decode(raw)?)
    } else {
        None
    };
    notification_subscribed(
        config,
        event,
        routes.as_ref().filter(|v| !v.is_none()),
        cursor.extract()?,
    )
}

#[pyfunction]
pub fn notification_recover_db(db: &Obj<'_>, now: f64) -> PyResult<()> {
    db.call_method1("execute", (sql::INTERRUPTED,))?;
    let rows = db
        .call_method1("execute", (sql::RETRIES,))?
        .call_method0("fetchall")?;
    for row in rows.try_iter()? {
        let row = row?;
        let config = row.get_item(1)?;
        let event = row.get_item(2)?;
        if !config.is_truthy()?
            || !event.is_truthy()?
            || !eligible(
                &decode(&config)?,
                &decode(&event)?,
                &row.get_item(3)?,
                &row.get_item(4)?,
            )?
        {
            db.call_method1("execute", (sql::CANCEL_RETRY, (now, row.get_item(0)?)))?;
        }
    }
    Ok(())
}

#[pyfunction]
pub fn notification_collect_db(db: &Obj<'_>, prepare: &Obj<'_>) -> PyResult<()> {
    db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
    let rows = db
        .call_method1("execute", (sql::CHANNELS,))?
        .call_method0("fetchall")?;
    for row in rows.try_iter()? {
        let row = row?;
        let config = decode(&row.get_item(0)?)?;
        if !config.get_item("enabled")?.is_truthy()? {
            continue;
        }
        let channel = config.get_item("id")?;
        let cursor = row.get_item(1)?;
        let mut last = cursor.clone();
        let events = db.call_method1("execute", (sql::EVENTS, (&cursor,)))?;
        for entry in events.try_iter()? {
            let entry = entry?;
            last = entry.get_item(0)?;
            let raw = entry.get_item(1)?;
            let event = decode(&raw)?;
            if eligible(&config, &event, &entry.get_item(2)?, &last)? {
                let prepared = prepare.call1((raw,))?;
                db.call_method1(
                    "execute",
                    (
                        sql::ENQUEUE,
                        (
                            prepared.get_item(0)?,
                            &channel,
                            event.get_item("event_id")?,
                            prepared.get_item(2)?,
                            prepared.get_item(1)?,
                        ),
                    ),
                )?;
            }
        }
        if !last.eq(cursor)? {
            db.call_method1("execute", (sql::ADVANCE, (last, channel)))?;
        }
    }
    Ok(())
}

fn can_retry(db: &Obj<'_>, row: &Obj<'_>, config: &Obj<'_>) -> PyResult<bool> {
    let channel = row.get_item(1)?;
    let revision = db
        .call_method1("execute", (sql::REVISION, (&channel,)))?
        .call_method0("fetchone")?;
    if revision.is_none()
        || !revision
            .get_item(0)?
            .eq(config.call_method1("get", ("routing_revision", 0))?)?
    {
        return Ok(false);
    }
    let payload = row.get_item(6)?;
    if payload.is_truthy()? {
        let event = decode(&payload)?;
        let route = db
            .call_method1("execute", (sql::ROUTES, (event.get_item("monitor_id")?,)))?
            .call_method0("fetchone")?;
        let raw = if route.is_none() {
            route
        } else {
            route.get_item(0)?
        };
        return eligible(config, &event, &raw, &row.get_item(7)?);
    }
    let id: String = row.get_item(2)?.extract()?;
    if let Some(monitor) = id.strip_prefix("started:") {
        return db
            .call_method1("execute", (sql::HAS_ROUTE, (monitor, channel)))?
            .call_method0("fetchone")?
            .get_item(0)?
            .is_truthy();
    }
    Ok(true)
}

#[pyfunction]
pub fn notification_deliver_db(
    factory: &Obj<'_>,
    now: f64,
    day: &str,
    send: &Obj<'_>,
    clock: &Obj<'_>,
) -> PyResult<()> {
    let claim = with_connection(factory, |db| {
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        let row = db
            .call_method1("execute", (sql::DUE, (now, now - 2., day)))?
            .call_method0("fetchone")?;
        if row.is_none() {
            return Ok(None);
        }
        let config = decode(&row.get_item(3)?)?;
        db.call_method1("execute", (sql::SENDING, (now, row.get_item(0)?)))?;
        db.call_method1("execute", (sql::BUDGET, (now, day, row.get_item(1)?)))?;
        Ok(Some((row, config)))
    })?;
    let Some((row, config)) = claim else {
        return Ok(());
    };
    let attempts = row.get_item(8)?.extract::<i64>()?.saturating_add(1);
    let result = send.call1((
        row.get_item(4)?,
        row.get_item(3)?,
        row.get_item(5)?,
        row.get_item(6)?,
    ))?;
    let mut receipt = sql::receipt(outcome(&result)?, attempts, now);
    with_connection(factory, |db| {
        db.call_method1("execute", ("BEGIN IMMEDIATE",))?;
        if receipt.0 == "retry" && !can_retry(db, &row, &config)? {
            receipt = sql::cancelled_retry();
        }
        db.call_method1(
            "execute",
            (
                sql::RECEIPT,
                (
                    receipt.0,
                    receipt.1,
                    receipt.2,
                    clock.call0()?,
                    row.get_item(0)?,
                ),
            ),
        )?;
        Ok(())
    })
}
