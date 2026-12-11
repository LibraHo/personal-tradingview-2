//! A scan job's latest full checkpoint, compact progress and ordered result journal.

use rusqlite::{
    params,
    types::{Value, ValueRef},
    Connection, OptionalExtension, Result, Row, TransactionBehavior,
};

pub const SCHEMA: &str = include_str!("scan_schema.sql");
pub const QUEUE_SCHEMA: &str = include_str!("scan_queue_schema.sql");

pub struct Checkpoint {
    pub job: Value,
    pub progress: Value,
    pub pending: Vec<Value>,
}

fn payload(row: &Row<'_>, index: usize) -> Result<Value> {
    Ok(match row.get_ref(index)? {
        ValueRef::Text(_) => Value::Text(row.get(index)?),
        other => other.into(),
    })
}

pub fn read(conn: &mut Connection, id: &str) -> Result<Option<Checkpoint>> {
    let tx = conn.transaction()?;
    read_checkpoint(&tx, id)
}

/// Read within an existing transaction, including unmerged progress rows.
pub fn read_checkpoint(conn: &Connection, id: &str) -> Result<Option<Checkpoint>> {
    let found = conn
        .query_row(
            "SELECT j.payload,h.payload FROM scan_jobs j
         LEFT JOIN scan_job_history h ON h.id=j.id WHERE j.id=?",
            [id],
            |r| Ok((payload(r, 0)?, payload(r, 1)?)),
        )
        .optional()?;
    let Some((job, progress)) = found else {
        return Ok(None);
    };
    let mut stmt = conn
        .prepare("SELECT payload FROM scan_job_pending_results WHERE job_id=? ORDER BY position")?;
    let pending = stmt
        .query_map([id], |r| payload(r, 0))?
        .collect::<Result<_>>()?;
    Ok(Some(Checkpoint {
        job,
        progress,
        pending,
    }))
}

pub fn save_progress(
    db: &mut Connection,
    id: &str,
    monitor: Option<&str>,
    progress: &str,
    result: Option<(i64, &str)>,
) -> Result<()> {
    let tx = db.transaction_with_behavior(behavior(monitor))?;
    if monitor_deleted(&tx, monitor)? {
        return Ok(());
    }
    if let Some((position, payload)) = result {
        tx.execute(
            "INSERT INTO scan_job_pending_results VALUES(?,?,?)",
            params![id, position, payload],
        )?;
    }
    tx.execute(
        "UPDATE scan_job_history SET payload=json_patch(payload,?) WHERE id=? AND status='running'",
        params![progress, id],
    )?;
    tx.commit()
}

fn behavior(monitor: Option<&str>) -> TransactionBehavior {
    if monitor.is_some() {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    }
}

fn monitor_deleted(db: &Connection, monitor: Option<&str>) -> Result<bool> {
    let Some(id) = monitor else { return Ok(false) };
    db.query_row(
        "SELECT 1 FROM scan_deleted_monitors WHERE id=?",
        [id],
        |_| Ok(()),
    )
    .optional()
    .map(|row| row.is_some())
}

pub enum SaveOutcome {
    Written,
    Deleted(Option<Checkpoint>),
}

/// Replace the base, fold the pending journal into it, and publish its new summary atomically.
pub fn save_checkpoint(
    db: &mut Connection,
    id: &str,
    monitor: Option<&str>,
    job: &str,
    updated: &Value,
    history: &[Value; 7],
) -> Result<SaveOutcome> {
    let tx = db.transaction_with_behavior(behavior(monitor))?;
    if monitor_deleted(&tx, monitor)? {
        return Ok(SaveOutcome::Deleted(read_checkpoint(&tx, id)?));
    }
    tx.execute(
        "INSERT OR REPLACE INTO scan_jobs VALUES(?,?,?)",
        params![id, job, updated],
    )?;
    tx.execute("DELETE FROM scan_job_pending_results WHERE job_id=?", [id])?;
    tx.execute(
        "INSERT OR REPLACE INTO scan_job_history VALUES(?,?,?,?,?,?,?)",
        rusqlite::params_from_iter(history),
    )?;
    tx.commit()?;
    Ok(SaveOutcome::Written)
}

/// A runner polls only the compact summary between units of work.
pub fn control_state(db: &Connection, id: &str) -> Result<Option<(Value, Value)>> {
    db.prepare_cached(
        "SELECT status,json_extract(payload,'$.controls') FROM scan_job_history WHERE id=?",
    )?
    .query_row([id], |r| Ok((payload(r, 0)?, payload(r, 1)?)))
    .optional()
}

/// Returns the new state, None for an idempotent command, or the public conflict message.
pub fn command(
    state: &str,
    action: &str,
) -> std::result::Result<Option<&'static str>, &'static str> {
    match (action, state) {
        ("pause", "paused" | "pausing") | ("resume", "queued" | "running") => Ok(None),
        ("pause", "queued") => Ok(Some("paused")),
        ("pause", "running") => Ok(Some("pausing")),
        ("pause", _) => Err("当前任务不能暂停"),
        ("resume", "pausing") => Ok(Some("running")),
        ("resume", "paused" | "interrupted") => Ok(Some("queued")),
        ("resume", _) => Err("只有暂停或中断的任务可以继续"),
        ("cancel", "completed" | "partial" | "cancelled" | "failed" | "interrupted") => Ok(None),
        ("cancel", "running" | "pausing" | "cancelling") => Ok(Some("cancelling")),
        ("cancel", _) => Ok(Some("cancelled")),
        _ => Err("操作须为 pause、resume 或 cancel"),
    }
}

pub enum QueueQuery {
    Recovery { cutoff: f64 },
    Startup,
    Positions,
}

pub fn queue_rows(db: &Connection, query: QueueQuery) -> Result<Vec<Vec<Value>>> {
    let (sql, args) = match query {
        QueueQuery::Recovery{cutoff} => ("SELECT payload FROM scan_jobs
            WHERE json_extract(payload,'$.status')='interrupted' AND updated>=?", vec![Value::Real(cutoff)]),
        QueueQuery::Startup => ("SELECT id,json_extract(payload,'$.monitor_id') FROM scan_jobs
            WHERE json_extract(payload,'$.status')='queued'
            ORDER BY coalesce(json_extract(payload,'$.queued_at'),json_extract(payload,'$.created')),id", vec![]),
        QueueQuery::Positions => ("SELECT id FROM scan_job_history WHERE status='queued' ORDER BY queued,id",vec![]),
    };
    let mut stmt = db.prepare_cached(sql)?;
    let count = stmt.column_count();
    let rows = stmt.query_map(rusqlite::params_from_iter(args), |row| {
        (0..count)
            .map(|i| payload(row, i))
            .collect::<Result<Vec<_>>>()
    })?;
    rows.collect()
}
