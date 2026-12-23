//! A scan job's latest full checkpoint, compact progress and ordered result journal.

use rusqlite::{
    params,
    types::{Value, ValueRef},
    Connection, OptionalExtension, Result, Row, TransactionBehavior,
};

/// Browser inbox cursors must round-trip as exact JavaScript integers.
/// A worker request is either a read, a mark-read, or a mark-read-and-clear.
pub const INBOX_MAX_CURSOR: i64 = 9_007_199_254_740_991;
pub fn valid_inbox_request(read: i64, clear: i64) -> bool {
    (0..=INBOX_MAX_CURSOR).contains(&read) && (clear == 0 || clear == read)
}

pub const RECEIPT_JOB: &str = "SELECT job_id FROM scan_requests WHERE request_id=?";
pub const SUMMARY_OMIT: [&str; 4] = ["results", "targets", "monitor_snapshot", "scope_snapshot"];
pub const EVENT_KEYS: [&str; 6] = [
    "monitor_id",
    "symbol",
    "market",
    "period",
    "plan_id",
    "confirmation",
];

/// Only catalogued field names enter the SQL text. The caller binds the
/// non-empty values in catalog order between the cursor and lookahead limit.
pub fn event_page(filters: [&str; 6], before: Option<i64>) -> std::result::Result<String, &'static str> {
    let mut sql = String::from("SELECT cursor,payload FROM scan_events WHERE cursor>?");
    for (field, value) in EVENT_KEYS.into_iter().zip(filters) {
        if value.is_empty() {
            continue;
        }
        if field == "confirmation" && !matches!(value, "confirmed" | "preview") {
            return Err("确认状态无效");
        }
        if matches!(field, "monitor_id" | "symbol") {
            sql.push_str(&format!(" AND {field}=?"));
        } else {
            sql.push_str(&format!(" AND json_extract(payload,'$.{field}')=?"));
        }
    }
    match before {
        Some(n) if n < 0 => return Err("分页无效"),
        Some(_) => sql.push_str(" AND cursor<? ORDER BY cursor DESC LIMIT ?"),
        None => sql.push_str(" ORDER BY cursor LIMIT ?"),
    }
    Ok(sql)
}

pub const SCHEMA: &str = include_str!("scan_schema.sql");
pub const QUEUE_SCHEMA: &str = include_str!("scan_queue_schema.sql");

pub const CHECKPOINT: &str = "SELECT j.payload,h.payload FROM scan_jobs j
         LEFT JOIN scan_job_history h ON h.id=j.id WHERE j.id=?";
pub const PENDING: &str = "SELECT payload FROM scan_job_pending_results WHERE job_id=? ORDER BY position";
// A provider may return after a pause, cancellation or restart has already
// folded this runner's journal. Only append when PATCH can advance the same
// history row. Both statements run in one transaction on both SQLite paths.
pub const APPEND: &str = "INSERT INTO scan_job_pending_results
    SELECT ?1,?2,?3 WHERE EXISTS (SELECT 1 FROM scan_job_history WHERE id=?1 AND status='running')";
pub const PATCH: &str = "UPDATE scan_job_history SET payload=json_patch(payload,?) WHERE id=? AND status='running'";
pub const UPSERT: &str = "INSERT OR REPLACE INTO scan_jobs VALUES(?,?,?)";
pub const CLEAR: &str = "DELETE FROM scan_job_pending_results WHERE job_id=?";
pub const CONTROL: &str = "SELECT status,json_extract(payload,'$.controls') FROM scan_job_history WHERE id=?";

pub const QUEUED_IDS: &str = "SELECT id FROM scan_job_history WHERE status='queued' ORDER BY queued,id";
pub const LATEST_PLAN_JOB: &str =
    "SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=? OR (
        json_extract(payload,'$.plan.id')=? AND json_extract(payload,'$.plan.version')=? AND
        json_extract(payload,'$.monitor_snapshot.follow_watchlists')=0 AND
        coalesce(json_extract(payload,'$.market_feed'),'')=? AND coalesce(json_extract(payload,'$.timing_version'),1)=?)
        ORDER BY json_extract(payload,'$.created') DESC LIMIT 1";

pub fn delivery_counts(outbox: bool) -> &'static str {
    if outbox {
        "SELECT s.job_id,coalesce(o.status,'skipped'),count(*) FROM scan_run_signals s
         LEFT JOIN notification_outbox o USING(event_id)
         WHERE s.job_id IN (SELECT value FROM json_each(?)) GROUP BY 1,2"
    } else {
        "SELECT s.job_id,'skipped',count(*) FROM scan_run_signals s
         WHERE s.job_id IN (SELECT value FROM json_each(?)) GROUP BY 1,2"
    }
}

/// Parameters follow the order of the enabled filters. No user-provided SQL.
pub fn history_page(filters: [bool; 4], mixed: bool, cursor: bool) -> String {
    let predicates = [
        if mixed { "(market=? OR market IS NULL)" } else { "market=?" },
        "plan_id=?",
        "status=?",
        "json_extract(payload,'$.monitor_id')=?",
    ];
    let mut clauses: Vec<_> = predicates.into_iter().zip(filters)
        .filter_map(|(clause, enabled)| enabled.then_some(clause)).collect();
    if cursor {
        clauses.push("(created<? OR (created=? AND id<?))");
    }
    let mut query = String::from("SELECT payload FROM scan_job_history");
    if !clauses.is_empty() {
        query.push_str(" WHERE ");
        query.push_str(&clauses.join(" AND "));
    }
    query.push_str(" ORDER BY created DESC,id DESC LIMIT ?");
    query
}

pub const PROGRESS_FIELDS: [&str; 7] = [
    "phase",
    "phase_started_at",
    "current_symbol",
    "current_period",
    "done",
    "matched_count",
    "updated",
];

pub const SIGNALS_BY_JOB: &str = "SELECT s.event_id,e.symbol,json_extract(e.payload,'$.period'),json_extract(e.payload,'$.confirmation'),
         json_extract(e.payload,'$.detected_at'),s.reason FROM scan_run_signals s JOIN scan_events e USING(event_id)
         WHERE s.job_id=? ORDER BY e.cursor";
pub const DELIVERIES_BY_JOB: &str = "SELECT o.channel_id,coalesce(json_extract(c.payload,'$.name'),o.channel_id),o.status,o.attempts,
          o.error,o.updated,s.event_id FROM scan_run_signals s JOIN notification_outbox o USING(event_id)
          LEFT JOIN notification_channels c ON c.id=o.channel_id WHERE s.job_id=? ORDER BY o.created";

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
            CHECKPOINT,
            [id],
            |r| Ok((payload(r, 0)?, payload(r, 1)?)),
        )
        .optional()?;
    let Some((job, progress)) = found else {
        return Ok(None);
    };
    let mut stmt = conn
        .prepare(PENDING)?;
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
            APPEND,
            params![id, position, payload],
        )?;
    }
    tx.execute(
        PATCH,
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
        crate::scan_submit::DELETED,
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
    replace_checkpoint(&tx, id, job, updated, history)?;
    tx.commit()?;
    Ok(SaveOutcome::Written)
}

/// All callers hold a transaction covering the snapshot and journal.
pub(crate) fn replace_checkpoint(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    job: &str,
    updated: &Value,
    history: &[Value; 7],
) -> Result<()> {
    tx.execute(
        UPSERT,
        params![id, job, updated],
    )?;
    tx.execute(CLEAR, [id])?;
    tx.execute(
        crate::scan_submit::HISTORY,
        rusqlite::params_from_iter(history),
    )?;
    Ok(())
}

/// A runner polls only the compact summary between units of work.
pub fn control_state(db: &Connection, id: &str) -> Result<Option<(Value, Value)>> {
    db.prepare_cached(
        CONTROL,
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
        QueueQuery::Positions => (QUEUED_IDS,vec![]),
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
