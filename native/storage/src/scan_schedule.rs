//! A consistent view of monitors and queue ownership for a scheduler tick.
use crate::{open_existing_writer, SqlValue};
use rusqlite::{params, Result, TransactionBehavior};
use std::{path::Path, time::Duration};

pub const EXPIRE: &str = "UPDATE scan_monitors SET payload=json_set(payload,
    '$.enabled',json('false'),'$.next_run',0,'$.force_run',json('false'),'$.updated',?),updated=?
    WHERE json_extract(payload,'$.enabled') AND json_extract(payload,'$.validity.mode')='until'
    AND json_extract(payload,'$.validity.expires_at')<=?";
pub const OWNERS: &str = "SELECT json_extract(payload,'$.monitor_id') FROM scan_jobs
    WHERE json_extract(payload,'$.status') IN ('running','queued','pausing','paused','cancelling')";
pub const MONITORS: &str = "SELECT payload FROM scan_monitors ORDER BY updated DESC";

pub struct Snapshot {
    pub active: Vec<SqlValue>,
    pub monitors: Vec<SqlValue>,
}

/// Commit before probing exchange calendars. Submission rechecks each snapshot
/// inside its own write transaction in case an operator edited it in the meantime.
pub fn snapshot(path: &Path, timeout: u64, now: SqlValue) -> Result<Snapshot> {
    let mut db = open_existing_writer(path)?;
    db.busy_timeout(Duration::from_millis(timeout))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(EXPIRE, params![now, now, now])?;
    let column = |sql: &str| -> Result<Vec<SqlValue>> {
        let mut stmt = tx.prepare(sql)?;
        let values = stmt.query_map([], |row| row.get(0))?;
        values.collect()
    };
    let active = column(OWNERS)?;
    let monitors = column(MONITORS)?;
    tx.commit()?;
    Ok(Snapshot { active, monitors })
}
