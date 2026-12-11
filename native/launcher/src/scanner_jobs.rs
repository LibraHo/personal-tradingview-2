//! The job checkpoint, its compact progress, search cursor and immutable request receipt.
use crate::{
    http_reply::{boolean, Reply},
    legacy_json::{json_bytes, stored},
};
use indexmap::IndexMap;
use nas_market_storage::jobs::{self, Checkpoint};
use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::value::{to_raw_value, RawValue};
use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

type Object = IndexMap<String, Box<RawValue>>;
type Output = rusqlite::Result<Option<Reply>>;
const PROGRESS: [&str; 7] = [
    "phase",
    "phase_started_at",
    "current_symbol",
    "current_period",
    "done",
    "matched_count",
    "updated",
];

fn missing() -> Reply {
    Reply::detail(404, "记录不存在")
}
fn parse_cell<T: DeserializeOwned>(cell: Value) -> Option<T> {
    serde_json::from_slice(&json_bytes(cell)?).ok()
}
fn field<T: DeserializeOwned>(obj: &Object, k: &str) -> Option<T> {
    serde_json::from_str(obj.get(k)?.get()).ok()
}
fn insert<T: Serialize>(obj: &mut Object, k: &str, value: T) -> Option<()> {
    obj.insert(k.into(), to_raw_value(&value).ok()?);
    Some(())
}
fn json<T: Serialize>(value: &T) -> Option<String> {
    stored(Value::Text(serde_json::to_string(value).ok()?), true)
}
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn boolean_field(obj: &Object, k: &str) -> Option<bool> {
    let Some(raw) = obj.get(k) else {
        return Some(false);
    };
    match raw.get() {
        "null" | "false" => Some(false),
        "true" => Some(true),
        v if v.starts_with('"') => field::<String>(obj, k).map(|v| !v.is_empty()),
        v => v.parse::<f64>().ok().map(|n| n != 0.),
    }
}

fn hydrate(data: Checkpoint) -> Option<Object> {
    let mut job: Object = parse_cell(data.job)?;
    if data.progress != Value::Null {
        let mut progress: Object = parse_cell(data.progress)?;
        for key in PROGRESS {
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

fn positions(db: &Connection) -> rusqlite::Result<HashMap<String, usize>> {
    let mut stmt =
        db.prepare("SELECT id FROM scan_job_history WHERE status='queued' ORDER BY queued,id")?;
    let ids = stmt.query_map([], |row| row.get::<_, String>(0))?;
    ids.enumerate().map(|(i, id)| Ok((id?, i + 1))).collect()
}

fn view(job: &mut Object, queue: &HashMap<String, usize>) -> Option<()> {
    let id: String = field(job, "id")?;
    let status: String = field(job, "status")?;
    let count = |key| {
        if job.contains_key(key) {
            field::<i64>(job, key)
        } else {
            Some(0)
        }
    };
    let total = count("total")?;
    let done = count("done")?;
    // Large imported counts retain the arbitrary-integer division of V1.
    if done.unsigned_abs() > 90_000_000_000_000 || total.unsigned_abs() > 9_000_000_000_000_000 {
        return None;
    }
    let progress = if total == 0 {
        None
    } else {
        Some(
            format!("{:.1}", (100 * done) as f64 / total as f64)
                .parse::<f64>()
                .ok()?,
        )
    };
    let current = now();
    let finished = if boolean_field(job, "finished")? {
        field::<f64>(job, "finished")?
    } else {
        current
    };
    let created = if job.contains_key("created") {
        field::<f64>(job, "created")?
    } else {
        current
    };
    let seconds = (finished - created).round_ties_even().max(0.);
    if !finished.is_finite()
        || !created.is_finite()
        || finished.abs() > 9_000_000_000_000_000.
        || created.abs() > 9_000_000_000_000_000.
        || seconds > 9_000_000_000_000_000.
    {
        return None;
    }
    let failures = if let Some(raw) = job.get("failures") {
        Some(
            serde_json::from_str::<Vec<&RawValue>>(raw.get())
                .ok()?
                .len(),
        )
    } else {
        None
    };
    insert(job, "job_id", &id)?;
    insert(
        job,
        "complete",
        matches!(
            status.as_str(),
            "completed" | "partial" | "cancelled" | "failed" | "interrupted"
        ),
    )?;
    insert(
        job,
        "ready",
        matches!(status.as_str(), "completed" | "partial"),
    )?;
    insert(job, "progress_percent", progress)?;
    insert(job, "elapsed_seconds", seconds as i64)?;
    if let Some(value) = failures {
        insert(job, "failure_count", value)?;
    } else if !job.contains_key("failure_count") {
        insert(job, "failure_count", 0)?;
    }
    insert(job, "reused", false)?;
    insert(job, "reuse_reason", None::<u8>)?;
    insert(
        job,
        "retry_after_seconds",
        matches!(
            status.as_str(),
            "queued" | "running" | "pausing" | "cancelling"
        )
        .then_some(5),
    )?;
    insert(
        job,
        "needs_action",
        matches!(status.as_str(), "paused" | "failed" | "interrupted"),
    )?;
    insert(
        job,
        "queue_position",
        if status == "queued" {
            queue.get(&id)
        } else {
            None
        },
    )
}

fn has_outbox(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='notification_outbox')",
        [],
        |row| row.get(0),
    )
}

fn raw_row(row: &rusqlite::Row<'_>, fields: &[&str]) -> rusqlite::Result<Option<Object>> {
    let mut object = Object::new();
    for (index, key) in fields.iter().enumerate() {
        let cell = row.get::<_, Value>(index)?;
        let result = match cell {
            Value::Null => insert(&mut object, key, None::<u8>),
            Value::Integer(n) => insert(&mut object, key, n),
            Value::Real(n) if n.is_finite() => insert(&mut object, key, n),
            Value::Text(text) => insert(&mut object, key, text),
            _ => None,
        };
        if result.is_none() {
            return Ok(None);
        }
    }
    Ok(Some(object))
}

fn audit(db: &Connection, id: &str) -> rusqlite::Result<Option<Box<RawValue>>> {
    let mut signals: IndexMap<String, (Object, Vec<Object>)> = IndexMap::new();
    let mut stmt=db.prepare("SELECT s.event_id,e.symbol,json_extract(e.payload,'$.period'),json_extract(e.payload,'$.confirmation'),
         json_extract(e.payload,'$.detected_at'),s.reason FROM scan_run_signals s JOIN scan_events e USING(event_id)
         WHERE s.job_id=? ORDER BY e.cursor")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let Some(signal) = raw_row(
            row,
            &[
                "event_id",
                "symbol",
                "period",
                "confirmation",
                "detected_at",
                "reason",
            ],
        )?
        else {
            return Ok(None);
        };
        signals.insert(row.get(0)?, (signal, Vec::new()));
    }
    if !signals.is_empty() && has_outbox(db)? {
        let mut delivery=db.prepare("SELECT o.channel_id,coalesce(json_extract(c.payload,'$.name'),o.channel_id),o.status,o.attempts,
          o.error,o.updated,s.event_id FROM scan_run_signals s JOIN notification_outbox o USING(event_id)
          LEFT JOIN notification_channels c ON c.id=o.channel_id WHERE s.job_id=? ORDER BY o.created")?;
        let mut rows = delivery.query([id])?;
        while let Some(row) = rows.next()? {
            let Some(item) = raw_row(
                row,
                &[
                    "channel_id",
                    "channel",
                    "status",
                    "attempts",
                    "error",
                    "updated",
                ],
            )?
            else {
                return Ok(None);
            };
            let Some((_, items)) = signals.get_mut(&row.get::<_, String>(6)?) else {
                return Ok(None);
            };
            items.push(item);
        }
    }
    let mut result = Vec::with_capacity(signals.len());
    for (mut signal, items) in signals.into_values() {
        if insert(&mut signal, "deliveries", items).is_none() {
            return Ok(None);
        }
        result.push(signal);
    }
    #[derive(Serialize)]
    struct Audit {
        known: bool,
        signals: Vec<Object>,
    }
    Ok(to_raw_value(&Audit {
        known: true,
        signals: result,
    })
    .ok())
}

fn push_counts(db: &Connection, jobs: &mut [Object]) -> rusqlite::Result<Option<()>> {
    let mut audited = IndexMap::new();
    for (i, job) in jobs.iter().enumerate() {
        match boolean_field(job, "push_audit_version") {
            Some(false) => continue,
            None => return Ok(None),
            Some(true) => {}
        }
        let Some(id) = field::<String>(job, "id") else {
            return Ok(None);
        };
        audited.insert(id, (i, IndexMap::<String, i64>::new()));
    }
    if audited.is_empty() {
        return Ok(Some(()));
    }
    let (join, state) = if has_outbox(db)? {
        (
            "LEFT JOIN notification_outbox o USING(event_id)",
            "coalesce(o.status,'skipped')",
        )
    } else {
        ("", "'skipped'")
    };
    let ids = serde_json::to_string(&audited.keys().collect::<Vec<_>>()).unwrap();
    let mut stmt = db.prepare(&format!(
        "SELECT s.job_id,{state},count(*) FROM scan_run_signals s {join}
        WHERE s.job_id IN (SELECT value FROM json_each(?)) GROUP BY 1,2"
    ))?;
    let mut rows = stmt.query([ids])?;
    while let Some(row) = rows.next()? {
        let Some((_, counts)) = audited.get_mut(&row.get::<_, String>(0)?) else {
            return Ok(None);
        };
        counts.insert(row.get(1)?, row.get(2)?);
    }
    for (i, counts) in audited.into_values() {
        if insert(&mut jobs[i], "push_counts", counts).is_none() {
            return Ok(None);
        }
    }
    Ok(Some(()))
}

pub(super) fn checkpoint_view(db: &Connection, checkpoint: Checkpoint) -> rusqlite::Result<Option<Object>> {
    let Some(mut job) = hydrate(checkpoint) else {
        return Ok(None);
    };
    let queue = if field::<String>(&job, "status").as_deref() == Some("queued") {
        positions(db)?
    } else {
        HashMap::new()
    };
    if view(&mut job, &queue).is_none() {
        return Ok(None);
    }
    Ok(Some(job))
}

pub fn get(db: &Connection, key: &str, query: &str, receipt: bool) -> Output {
    let summary = if receipt {
        true
    } else {
        let value = form_urlencoded::parse(query.as_bytes())
            .filter(|(k, _)| k == "summary")
            .last();
        let Some(flag) = boolean(value.as_ref().map_or("false", |(_, v)| v.as_ref())) else {
            return Ok(None);
        };
        flag
    };
    let id = if receipt {
        if key.chars().count() > 128 {
            return Ok(Some(Reply::detail(422, "请求编号长度无效")));
        }
        let row = db
            .query_row(
                "SELECT job_id FROM scan_requests WHERE request_id=?",
                [key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        let Some(id) = row else {
            return Ok(Some(missing()));
        };
        id
    } else {
        key.to_owned()
    };
    let Some(checkpoint) = jobs::read_checkpoint(db, &id)? else {
        return Ok(Some(missing()));
    };
    let Some(mut job) = checkpoint_view(db, checkpoint)? else { return Ok(None); };
    if summary {
        for name in ["results", "targets", "monitor_snapshot", "scope_snapshot"] {
            job.shift_remove(name);
        }
    } else if boolean_field(&job, "monitor_id") != Some(false) {
        let data = match boolean_field(&job, "push_audit_version") {
            Some(true) => {
                let Some(ident) = field::<String>(&job, "id") else {
                    return Ok(None);
                };
                let Some(audit) = audit(db, &ident)? else {
                    return Ok(None);
                };
                audit
            }
            Some(false) => RawValue::from_string(r#"{"known":false}"#.into()).unwrap(),
            None => return Ok(None),
        };
        job.insert("push_audit".into(), data);
    }
    Ok(json(&job).map(|json| Reply { code: 200, json }))
}

pub fn list(db: &Connection, query: &str) -> Output {
    let fields: IndexMap<_, _> = form_urlencoded::parse(query.as_bytes()).collect();
    let param = |k: &str| fields.get(k).map_or("", |s| s.as_ref());
    let limit = fields
        .get("limit")
        .map_or("100", |s| s.as_ref())
        .parse::<usize>()
        .ok();
    let mixed = boolean(fields.get("include_mixed").map_or("false", |s| s.as_ref()));
    let Some((limit, mixed)) = limit.zip(mixed) else {
        return Ok(None);
    };
    if !(1..=100).contains(&limit)
        || param("monitor_id").chars().count() > 128
        || param("cursor").chars().count() > 256
    {
        return Ok(None);
    }
    if !matches!(param("market"), "" | "CN" | "US") {
        return Ok(Some(Reply::detail(422, "市场须为 CN 或 US")));
    }
    let mut predicates = Vec::new();
    let mut params = Vec::new();
    for key in ["market", "plan_id", "status", "monitor_id"] {
        if !param(key).is_empty() {
            predicates.push(match key {
                "market" if mixed => "(market=? OR market IS NULL)".into(),
                "monitor_id" => "json_extract(payload,'$.monitor_id')=?".into(),
                other => format!("{other}=?"),
            });
            params.push(Value::Text(param(key).into()));
        }
    }
    if let Some(cursor) = fields.get("cursor").filter(|v| !v.is_empty()) {
        let Some((stamp, id)) = cursor.rsplit_once(':') else {
            return Ok(Some(Reply::detail(422, "任务历史游标无效")));
        };
        let Ok(stamp) = stamp.trim().parse::<f64>() else {
            return Ok(None);
        };
        if !stamp.is_finite() || stamp < 0. || !(1..=128).contains(&id.chars().count()) {
            return Ok(Some(Reply::detail(422, "任务历史游标无效")));
        }
        predicates.push("(created<? OR (created=? AND id<?))".into());
        params.extend([
            Value::Real(stamp),
            Value::Real(stamp),
            Value::Text(id.into()),
        ]);
    }
    let predicate = if predicates.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", predicates.join(" AND "))
    };
    let mut stmt = db.prepare(&format!(
        "SELECT payload FROM scan_job_history{predicate} ORDER BY created DESC,id DESC LIMIT ?"
    ))?;
    params.push(Value::Integer(limit as i64 + 1));
    let mut jobs = Vec::new();
    for cell in stmt.query_map(params_from_iter(params), |r| r.get(0))? {
        let Some(job) = parse_cell::<Object>(cell?) else {
            return Ok(None);
        };
        jobs.push(job);
    }
    if push_counts(db, &mut jobs)?.is_none() {
        return Ok(None);
    }
    let queue = positions(db)?;
    let more = jobs.len() > limit;
    jobs.truncate(limit);
    let mut items = Vec::new();
    for job in &mut jobs {
        if view(job, &queue).is_none() {
            return Ok(None);
        }
        let Some(item) = json(job) else {
            return Ok(None);
        };
        items.push(item);
    }
    let cursor = if more {
        let last = jobs.last().unwrap();
        if !last.contains_key("updated") {
            return Ok(None);
        }
        let Some(stamp) = last.get("created").or_else(|| last.get("updated")) else {
            return Ok(None);
        };
        if stamp.get().parse::<f64>().is_err() {
            return Ok(None);
        }
        let Some(time) = stored(Value::Text(stamp.get().into()), false) else {
            return Ok(None);
        };
        let Some(id) = field::<String>(last, "id") else {
            return Ok(None);
        };
        serde_json::to_string(&format!("{time}:{id}")).unwrap()
    } else {
        "null".into()
    };
    Ok(Some(Reply {
        code: 200,
        json: format!(
            r#"{{"items":[{}],"has_more":{more},"next_cursor":{cursor}}}"#,
            items.join(",")
        ),
    }))
}
