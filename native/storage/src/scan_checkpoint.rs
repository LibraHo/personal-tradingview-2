//! Read and checkpoint a job without re-encoding nested indicator parameters
//! or rounding legacy numeric inputs. Queue control and HTTP reads share this merge.
use crate::{
    jobs::{self, Checkpoint},
    scan_submit,
};
use indexmap::IndexMap;
use rusqlite::{types::Value, Connection, OptionalExtension, Result, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{
    value::{to_raw_value, RawValue},
    Value as Json,
};
pub type Object = IndexMap<String, Box<RawValue>>;

fn parse_cell<T: DeserializeOwned>(cell: Value) -> Option<T> {
    match cell {
        Value::Text(s) => serde_json::from_str(&s).ok(),
        Value::Blob(bytes) => serde_json::from_slice(&bytes).ok(),
        _ => None,
    }
}
fn field<T: DeserializeOwned>(obj: &Object, k: &str) -> Option<T> {
    serde_json::from_str(obj.get(k)?.get()).ok()
}
fn insert<T: Serialize>(obj: &mut Object, k: &str, value: T) -> Option<()> {
    obj.insert(k.into(), to_raw_value(&value).ok()?);
    Some(())
}
pub fn hydrate(data: Checkpoint) -> Option<Object> {
    let mut job: Object = parse_cell(data.job)?;
    if data.progress != Value::Null {
        let mut progress: Object = parse_cell(data.progress)?;
        for key in jobs::PROGRESS_FIELDS {
            if let Some(value) = progress.shift_remove(key) {
                job.insert(key.into(), value);
            }
        }
    }
    if !data.pending.is_empty() {
        let mut results: Vec<Box<RawValue>> = field(&job, "results")?;
        let mut failures: Option<Vec<Box<RawValue>>> = None;
        for cell in data.pending {
            let row: Box<RawValue> = parse_cell(cell)?;
            let record: Object = serde_json::from_str(row.get()).ok()?;
            if field::<String>(&record, "status")? == "failed" {
                if failures.is_none() {
                    failures = Some(field(&job, "failures")?);
                }
                failures.as_mut()?.push(row.clone());
            }
            results.push(row);
        }
        insert(&mut job, "results", results)?;
        if let Some(items) = failures {
            insert(&mut job, "failures", items)?;
        }
    }
    Some(job)
}

/// No mutation is made for an incompatible row. The embedded adapter can
/// still read jobs stored by an application with custom SQLite converters.
pub enum Decision {
    Unsupported,
    Missing,
    Conflict(&'static str),
    Unchanged,
    Changed {
        state: &'static str,
        monitor: Option<String>,
    },
}

fn raw(value: impl Serialize) -> Box<RawValue> {
    to_raw_value(&value).expect("finite job metadata")
}

fn nullable_text(obj: &Object, key: &str) -> Option<Option<String>> {
    match obj.get(key).map(|v| v.get()) {
        Some("null") | None => Some(None),
        Some(s) => serde_json::from_str(s).ok().map(Some),
    }
}
fn object(obj: &Object, key: &str) -> Option<Object> {
    match obj.get(key).map(|v| v.get()) {
        Some("null") | None => Some(Object::new()),
        Some(s) => serde_json::from_str(s).ok(),
    }
}
fn length(obj: &Object, key: &str) -> Option<usize> {
    match obj.get(key).map(|v| v.get()) {
        Some("null") | None => Some(0),
        Some(s) => Some(serde_json::from_str::<Vec<&RawValue>>(s).ok()?.len()),
    }
}

pub fn history_for_payload(payload: &str, id: &str) -> Option<[Value; 7]> {
    let obj: Object = serde_json::from_str(payload).ok()?;
    if field::<String>(&obj, "id")?.as_str() != id {
        return None;
    }
    history(&obj)
}

/// Rebuild the compact row from the hydrated job. Keep large plan and result
/// arrays out of the history index and retain the original FIFO timestamp.
pub fn history(job: &Object) -> Option<[Value; 7]> {
    let mut summary = IndexMap::<&str, &RawValue>::new();
    for (key, value) in job {
        if !matches!(
            key.as_str(),
            "plan"
                | "execution_plan"
                | "scope_snapshot"
                | "results"
                | "targets"
                | "monitor_snapshot"
                | "failures"
        ) {
            summary.insert(key, value);
        }
    }
    let plan = object(job, "plan")?;
    let scope = object(&plan, "scope")?;
    let null = raw(());
    let conditions = raw(length(&plan, "rules")?);
    let failures = raw(length(job, "failures")?);
    summary.insert("plan_name", plan.get("name").unwrap_or(&null));
    summary.insert("plan_version", plan.get("version").unwrap_or(&null));
    summary.insert("market", scope.get("market").unwrap_or(&null));
    summary.insert("live", plan.get("live").unwrap_or(&null));
    summary.insert("condition_count", &conditions);
    summary.insert("failure_count", &failures);

    // Match the separators of the original SQLite writer without re-encoding
    // nested values or rounding numbers from the checkpoint.
    let mut payload = String::from("{");
    for (index, (key, value)) in summary.into_iter().enumerate() {
        if index > 0 {
            payload.push_str(", ");
        }
        payload.push_str(&serde_json::to_string(key).ok()?);
        payload.push_str(": ");
        payload.push_str(value.get());
    }
    payload.push('}');
    let created = if job.contains_key("created") {
        field::<f64>(job, "created")?
    } else {
        field(job, "updated")?
    };
    let queued = if job.contains_key("queued_at") {
        field::<f64>(job, "queued_at")?
    } else {
        created
    };
    Some([
        Value::Text(field(job, "id")?),
        Value::Real(created),
        Value::Real(queued),
        Value::Text(field(job, "status")?),
        nullable_text(&scope, "market")?.into(),
        nullable_text(&plan, "id")?.into(),
        Value::Text(payload),
    ])
}

fn transition(job: &mut Object, state: &str, action: &str, now: f64, deleted: bool) -> Option<()> {
    let mut controls: Vec<Box<RawValue>> = if job.contains_key("controls") {
        field(job, "controls")?
    } else {
        vec![]
    };
    let mut audit = IndexMap::from([("action", raw(action)), ("time", raw(now))]);
    if deleted {
        audit.insert("reason", raw("monitor_deleted"));
        insert(job, "recoverable", false)?;
        insert(job, "error", "监控任务已删除")?;
        insert(job, "current_symbol", ())?;
        insert(job, "current_period", ())?;
    }
    controls.push(raw(audit));
    insert(job, "controls", controls)?;
    insert(job, "status", state)?;
    insert(job, "updated", now)?;
    if matches!(state, "queued" | "paused" | "cancelled") {
        insert(job, "phase", state)?;
    }
    match state {
        "queued" => {
            insert(job, "queued_at", now)?;
            insert(job, "finished", ())?;
            insert(job, "error", ())?;
        }
        "paused" => insert(job, "paused_at", now)?,
        "cancelled" => insert(job, "finished", now)?,
        _ => {}
    }
    Some(())
}

/// Called synchronously on the scheduler loop. Only after the transaction has
/// committed may the scheduler queue or cancel a task, or finish its monitor.
pub fn control(db: &mut Connection, id: &str, action: &str, now: f64) -> Result<Decision> {
    use Decision::*;
    if !now.is_finite() {
        return Ok(Unsupported);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(data) = jobs::read_checkpoint(&tx, id)? else {
        return Ok(Missing);
    };
    let Some(mut job) = hydrate(data) else {
        return Ok(Unsupported);
    };
    let (Some(status), Some(monitor)) = (
        field::<String>(&job, "status"),
        nullable_text(&job, "monitor_id"),
    ) else {
        return Ok(Unsupported);
    };
    if field::<String>(&job, "id").as_deref() != Some(id) {
        return Ok(Unsupported);
    }
    let monitor = monitor.filter(|s| !s.is_empty());
    if let Some(key) = monitor.as_deref() {
        if action == "resume" {
            let Some(cell) = tx
                .query_row(scan_submit::MONITOR, [key], |r| r.get(0))
                .optional()?
            else {
                return Ok(Missing);
            };
            let Some(row) = parse_cell::<Json>(cell).filter(Json::is_object) else {
                return Ok(Unsupported);
            };
            match crate::monitor_schedule::validity_status(&row, now) {
                Some("active") => {}
                Some(_) => return Ok(Conflict("此监控已失效，无法继续")),
                None => return Ok(Unsupported),
            }
        } else if tx
            .query_row(scan_submit::DELETED, [key], |r| r.get::<_, i64>(0))
            .optional()?
            .is_some()
        {
            return Ok(Unsupported);
        }
    }
    let state = match jobs::command(&status, action) {
        Ok(None) => return Ok(Unchanged),
        Err(detail) => return Ok(Conflict(detail)),
        Ok(Some(state)) => state,
    };
    if transition(&mut job, state, action, now, false).is_none() {
        return Ok(Unsupported);
    }
    let Some(row) = history(&job) else {
        return Ok(Unsupported);
    };
    let Ok(payload) = serde_json::to_string(&job) else {
        return Ok(Unsupported);
    };
    jobs::replace_checkpoint(&tx, id, &payload, &Value::Real(now), &row)?;
    tx.commit()?;
    Ok(Changed { state, monitor })
}

pub enum Removal {
    Missing,
    NeedsRunner,
    Unsupported,
    Removed(Vec<String>),
}

/// An idle monitor can be deleted by the public listener. If any live job
/// exists, the scheduler must own the full transaction and drain its runners.
pub fn delete_monitor(
    db: &mut Connection,
    id: &str,
    now: f64,
    owns_runners: bool,
) -> Result<Removal> {
    use Removal::*;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let active = {
        let mut stmt = tx.prepare(
            "SELECT id FROM scan_job_history
            WHERE json_extract(payload,'$.monitor_id')=? AND status IN
            ('queued','running','pausing','paused','cancelling')",
        )?;
        let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>>>()?
    };
    if !active.is_empty() && !owns_runners {
        return Ok(NeedsRunner);
    }
    if tx.execute("DELETE FROM scan_monitors WHERE id=?", [id])? == 0 {
        return Ok(
            if tx
                .query_row(scan_submit::DELETED, [id], |r| r.get::<_, i64>(0))
                .optional()?
                .is_some()
            {
                Removed(vec![])
            } else {
                Missing
            },
        );
    }
    tx.execute("INSERT INTO scan_deleted_monitors VALUES(?)", [id])?;
    tx.execute(
        "INSERT OR REPLACE INTO monitor_push_routes VALUES(?,'{}')",
        [id],
    )?;
    let configured:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='notification_channels')",[],|r|r.get(0))?;
    if configured
        && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM notification_channels)",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        tx.execute(
            "UPDATE notification_outbox SET status='cancelled',updated=?
            WHERE status IN ('pending','retry') AND (event_id=? OR event_id IN
            (SELECT event_id FROM scan_events WHERE monitor_id=?))",
            rusqlite::params![now, format!("started:{id}"), id],
        )?;
    }
    tx.execute("DELETE FROM scan_checkpoints WHERE monitor_id=?", [id])?;
    for key in &active {
        let Some(mut job) = jobs::read_checkpoint(&tx, key)?.and_then(hydrate) else {
            return Ok(Unsupported);
        };
        if field::<String>(&job, "id").as_ref() != Some(key)
            || field::<String>(&job, "monitor_id").as_deref() != Some(id)
            || transition(&mut job, "cancelled", "cancel", now, true).is_none()
        {
            return Ok(Unsupported);
        }
        let Some(row) = history(&job) else {
            return Ok(Unsupported);
        };
        let Ok(payload) = serde_json::to_string(&job) else {
            return Ok(Unsupported);
        };
        jobs::replace_checkpoint(&tx, key, &payload, &Value::Real(now), &row)?;
    }
    tx.commit()?;
    Ok(Removed(active))
}
