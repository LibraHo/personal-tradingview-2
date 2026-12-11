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
    if let Some(m) = q.monitor.filter(|m| !m.is_empty()) {
        if tx
            .query_row(
                "SELECT 1 FROM scan_deleted_monitors WHERE id=?",
                [m],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Ok(if q.scheduled {
                Outcome::Skipped
            } else {
                Outcome::Conflict("此监控已删除")
            });
        }
    }
    if let Some(key) = q.request {
        let receipt = tx
            .query_row(
                "SELECT fingerprint,job_id FROM scan_requests WHERE request_id=?",
                [key],
                |r| Ok((r.get::<_, SqlValue>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        if let Some((previous, id)) = receipt {
            if previous != SqlValue::Text(q.fingerprint.to_owned()) {
                let stored=tx.query_row("SELECT coalesce(json_extract(payload,'$.timing_version'),1) FROM scan_jobs WHERE id=?",[&id],first).optional()?;
                let ok = match stored {
                    Some(timing) => compatible(previous, timing).map_err(Error::Input)?,
                    None => false,
                };
                if !ok {
                    return Ok(Outcome::Conflict("同一 request_id 已用于不同扫描参数"));
                }
            }
            return Ok(Outcome::Job {
                id,
                reason: Some("request_id"),
            });
        }
    }
    let mut existing:Option<String>=tx.query_row("SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
        AND json_extract(payload,'$.monitor_id') IS ? AND json_extract(payload,'$.status') IN ('queued','running','pausing','paused','cancelling')
        ORDER BY json_extract(payload,'$.created') LIMIT 1",params![q.fingerprint,q.monitor],|r|r.get(0)).optional()?;
    let mut reason = Some("active_job");
    if existing.is_none() {
        if let Some(since) = q.fresh_since {
            existing=tx.query_row("SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=?
                AND json_extract(payload,'$.status')='completed' AND json_extract(payload,'$.reuse_before')>?
                AND json_extract(payload,'$.monitor_id') IS NULL AND json_extract(payload,'$.finished')>=?
                ORDER BY json_extract(payload,'$.finished') DESC LIMIT 1",params![q.fingerprint,q.now,since],|r|r.get(0)).optional()?;
            reason = Some("fresh_result");
        }
    }
    let id = match existing {
        Some(id) => id,
        None => {
            reason = None;
            next_id().map_err(Error::Input)?
        }
    };
    if q.scheduled {
        let row = tx
            .query_row(
                "SELECT payload FROM scan_monitors WHERE id=?",
                [q.monitor],
                first,
            )
            .optional()?;
        let Some(raw) = row else {
            return Ok(Outcome::Skipped);
        };
        let Some((payload, updated)) = schedule(raw, &id).map_err(Error::Input)? else {
            return Ok(Outcome::Skipped);
        };
        tx.execute(
            "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
            params![payload, updated, q.monitor],
        )?;
    }
    if reason.is_none() {
        let workspace = tx
            .query_row(
                "SELECT value FROM settings WHERE key='workspace'",
                [],
                first,
            )
            .optional()?;
        let (payload, summary) = make_job(&id, workspace).map_err(Error::Input)?;
        tx.execute(
            "INSERT INTO scan_jobs(id,payload,updated) VALUES(?,?,?)",
            params![id, payload, q.now],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO scan_job_history VALUES(?,?,?,?,?,?,?)",
            rusqlite::params_from_iter(summary),
        )?;
    }
    if let Some(key) = q.request {
        tx.execute(
            "INSERT INTO scan_requests VALUES(?,?,?,?)",
            params![key, q.fingerprint, id, q.now],
        )?;
    }
    tx.commit()?;
    Ok(Outcome::Job { id, reason })
}
