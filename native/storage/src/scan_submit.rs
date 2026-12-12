//! One writer claims the monitor slot, request ID, queued job and compact history row.
use crate::SqlValue;
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use std::{path::Path, time::Duration};

pub struct Submit<'a> {
    pub path: &'a Path,
    pub timeout: u64,
    pub fingerprint: &'a str,
    pub monitor: Option<&'a str>,
    pub request: Option<&'a str>,
    pub now: f64,
    pub fresh_since: Option<f64>,
    pub scheduled: bool,
}

pub enum Outcome {
    Skipped,
    Conflict(&'static str),
    Job {
        id: String,
        reason: Option<&'static str>,
    },
}

pub enum Error<E> {
    Sql(rusqlite::Error),
    Input(E),
}
impl<E> From<rusqlite::Error> for Error<E> {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sql(value)
    }
}

fn first(row: &rusqlite::Row<'_>) -> Result<SqlValue> {
    row.get(0)
}

pub const DELETED: &str = "SELECT 1 FROM scan_deleted_monitors WHERE id=?";
pub const RECEIPT: &str = "SELECT fingerprint,job_id FROM scan_requests WHERE request_id=?";
pub const TIMING: &str =
    "SELECT coalesce(json_extract(payload,'$.timing_version'),1) FROM scan_jobs WHERE id=?";
pub const ACTIVE: &str = "SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
    AND json_extract(payload,'$.monitor_id') IS ? AND json_extract(payload,'$.status') IN ('queued','running','pausing','paused','cancelling')
    ORDER BY json_extract(payload,'$.created') LIMIT 1";
pub const FRESH: &str = "SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
    AND json_extract(payload,'$.status')='completed' AND json_extract(payload,'$.reuse_before')>?
    AND json_extract(payload,'$.monitor_id') IS NULL AND json_extract(payload,'$.finished')>=?
    ORDER BY json_extract(payload,'$.finished') DESC LIMIT 1";
pub const MONITOR: &str = "SELECT payload FROM scan_monitors WHERE id=?";
pub const UPDATE_MONITOR: &str = "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?";
pub const WORKSPACE: &str = "SELECT value FROM settings WHERE key='workspace'";
pub const INSERT: &str = "INSERT INTO scan_jobs(id,payload,updated) VALUES(?,?,?)";
pub const HISTORY: &str = "INSERT OR REPLACE INTO scan_job_history VALUES(?,?,?,?,?,?,?)";
pub const REMEMBER: &str = "INSERT INTO scan_requests VALUES(?,?,?,?)";

pub enum Selection {
    Return(Outcome),
    Claim {
        id: String,
        reason: Option<&'static str>,
    },
}

/// Resolve the request while the caller holds its write lock. Replaying a
/// receipt must not advance a schedule or write a second receipt. Forced jobs
/// still coalesce with a running scan, but never reuse a completed result.
pub fn select<E>(
    deleted: bool,
    scheduled: bool,
    receipt: impl FnOnce() -> std::result::Result<Option<(String, bool)>, E>,
    active: impl FnOnce() -> std::result::Result<Option<String>, E>,
    fresh: impl FnOnce() -> std::result::Result<Option<String>, E>,
    allocate: impl FnOnce() -> std::result::Result<String, E>,
) -> std::result::Result<Selection, E> {
    if deleted {
        return Ok(Selection::Return(if scheduled {
            Outcome::Skipped
        } else {
            Outcome::Conflict("此监控已删除")
        }));
    }
    if let Some((id, compatible)) = receipt()? {
        return Ok(Selection::Return(if compatible {
            Outcome::Job {
                id,
                reason: Some("request_id"),
            }
        } else {
            Outcome::Conflict("同一 request_id 已用于不同扫描参数")
        }));
    }
    let (id, reason) = if let Some(id) = active()? {
        (id, Some("active_job"))
    } else if let Some(id) = fresh()? {
        (id, Some("fresh_result"))
    } else {
        (allocate()?, None)
    };
    Ok(Selection::Claim { id, reason })
}

pub fn submit<E>(
    q: Submit,
    next_id: impl FnOnce() -> std::result::Result<String, E>,
    compatible: impl FnOnce(SqlValue, SqlValue) -> std::result::Result<bool, E>,
    schedule: impl FnOnce(SqlValue, &str) -> std::result::Result<Option<(String, f64)>, E>,
    make_job: impl FnOnce(&str, Option<SqlValue>) -> std::result::Result<(String, [SqlValue; 7]), E>,
) -> std::result::Result<Outcome, Error<E>> {
    let mut db = Connection::open_with_flags(q.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_millis(q.timeout))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let deleted = match q.monitor.filter(|m| !m.is_empty()) {
        Some(m) => tx.prepare_cached(DELETED)?.exists([m])?,
        None => false,
    };
    let selected = select::<Error<E>>(
        deleted,
        q.scheduled,
        || {
            let Some(key) = q.request else {
                return Ok(None);
            };
            let receipt = tx
                .query_row(RECEIPT, [key], |r| {
                    Ok((r.get::<_, SqlValue>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?;
            let Some((previous, id)) = receipt else {
                return Ok(None);
            };
            let matches = if previous == SqlValue::Text(q.fingerprint.to_owned()) {
                true
            } else if let Some(timing) = tx.query_row(TIMING, [&id], first).optional()? {
                compatible(previous, timing).map_err(Error::Input)?
            } else {
                false
            };
            Ok(Some((id, matches)))
        },
        || {
            Ok(tx
                .query_row(ACTIVE, params![q.fingerprint, q.monitor], |r| r.get(0))
                .optional()?)
        },
        || match q.fresh_since {
            None => Ok(None),
            Some(since) => Ok(tx
                .query_row(FRESH, params![q.fingerprint, q.now, since], |r| r.get(0))
                .optional()?),
        },
        || next_id().map_err(Error::Input),
    )?;
    let (id, reason) = match selected {
        Selection::Return(result) => return Ok(result),
        Selection::Claim { id, reason } => (id, reason),
    };
    if q.scheduled {
        let row = tx.query_row(MONITOR, [q.monitor], first).optional()?;
        let Some(raw) = row else {
            return Ok(Outcome::Skipped);
        };
        let Some((payload, updated)) = schedule(raw, &id).map_err(Error::Input)? else {
            return Ok(Outcome::Skipped);
        };
        tx.execute(UPDATE_MONITOR, params![payload, updated, q.monitor])?;
    }
    if reason.is_none() {
        let workspace = tx.query_row(WORKSPACE, [], first).optional()?;
        let (payload, summary) = make_job(&id, workspace).map_err(Error::Input)?;
        tx.execute(INSERT, params![id, payload, q.now])?;
        tx.execute(HISTORY, rusqlite::params_from_iter(summary))?;
    }
    if let Some(key) = q.request {
        tx.execute(REMEMBER, params![key, q.fingerprint, id, q.now])?;
    }
    tx.commit()?;
    Ok(Outcome::Job { id, reason })
}
