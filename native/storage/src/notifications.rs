//! Durable claims and delivery receipts for the scanner notification outbox.
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use serde_json::Value;

// Shared by file-backed and embedded SQLite connections.
pub const DUE: &str = "SELECT o.id,o.channel_id,o.event_id,c.payload,c.secret,o.message,
        e.payload,e.cursor,o.attempts FROM notification_outbox o JOIN notification_channels c ON c.id=o.channel_id
        LEFT JOIN scan_events e ON e.event_id=o.event_id
        WHERE o.status IN ('pending','retry') AND o.next_attempt<=?1 AND c.last_attempt<=?2
        AND (c.budget_day<>?3 OR c.budget_used<json_extract(c.payload,'$.daily_limit'))
        AND (json_extract(c.payload,'$.enabled')=1 OR o.event_id LIKE 'test:%')
        ORDER BY o.created LIMIT 1";
pub const SENDING: &str =
    "UPDATE notification_outbox SET status='sending',attempts=attempts+1,updated=? WHERE id=?";
pub const BUDGET: &str =
    "UPDATE notification_channels SET last_attempt=?1,budget_used=CASE WHEN budget_day=?2
            THEN budget_used+1 ELSE 1 END,budget_day=?2 WHERE id=?3";
pub const RECEIPT: &str =
    "UPDATE notification_outbox SET status=?,error=?,next_attempt=?,updated=? WHERE id=?";
pub const INTERRUPTED: &str = "UPDATE notification_outbox SET status='unknown',error='服务中断，无法确认接收端是否接收；请核对后再处理' WHERE status='sending'";
pub const RETRIES: &str = "SELECT o.id,c.payload,e.payload,r.bindings,e.cursor
            FROM notification_outbox o LEFT JOIN notification_channels c ON c.id=o.channel_id
            LEFT JOIN scan_events e ON e.event_id=o.event_id LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id
            WHERE o.status='retry' AND o.event_id NOT LIKE 'test:%' AND o.event_id NOT LIKE 'started:%'";
pub const CANCEL_RETRY: &str =
    "UPDATE notification_outbox SET status='cancelled',updated=? WHERE id=?";
pub const EVENTS: &str = "SELECT e.cursor,e.payload,r.bindings FROM scan_events e
            LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id
            WHERE e.cursor>? ORDER BY e.cursor LIMIT 500";
pub const ENQUEUE: &str = "INSERT OR IGNORE INTO notification_outbox
            (id,channel_id,event_id,message,status,created,updated) VALUES(?1,?2,?3,?4,'pending',?5,?5)";
pub const ADVANCE: &str = "UPDATE notification_channels SET cursor=? WHERE id=?";
pub const CHANNELS: &str = "SELECT payload,cursor FROM notification_channels";
pub const REVISION: &str = "SELECT coalesce(json_extract(payload,'$.routing_revision'),0)
        FROM notification_channels WHERE id=?";
pub const ROUTES: &str = "SELECT bindings FROM monitor_push_routes WHERE monitor_id=?";
pub const HAS_ROUTE: &str =
    "SELECT EXISTS(SELECT 1 FROM monitor_push_routes r,json_each(r.bindings) route
            WHERE r.monitor_id=? AND route.key=?)";

pub struct Delivery {
    id: String,
    channel: String,
    event_id: String,
    pub config: String,
    pub secret: String,
    pub message: String,
    pub event: Option<String>,
    cursor: Option<i64>,
    attempts: i64,
}

fn json(source: &str) -> Result<Value> {
    serde_json::from_str(source).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub fn claim(db: &mut Connection, now: f64, day: &str) -> Result<Option<Delivery>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let item = tx
        .query_row(DUE, params![now, now - 2., day], |r| {
            Ok(Delivery {
                id: r.get(0)?,
                channel: r.get(1)?,
                event_id: r.get(2)?,
                config: r.get(3)?,
                secret: r.get(4)?,
                message: r.get(5)?,
                event: r.get(6)?,
                cursor: r.get(7)?,
                attempts: r.get::<_, i64>(8)? + 1,
            })
        })
        .optional()?;
    if let Some(row) = &item {
        json(&row.config)?;
        tx.execute(SENDING, params![now, row.id])?;
        tx.execute(BUDGET, params![now, day, row.channel])?;
    }
    tx.commit()?;
    Ok(item)
}

pub fn subscribed(
    config: &Value,
    event: &Value,
    binding: Option<&str>,
    cursor: i64,
) -> Result<bool> {
    if config["enabled"] != true {
        return Ok(false);
    }
    let matches =
        |confirmation: &Value| confirmation == "all" || *confirmation == event["confirmation"];
    if let Some(raw) = binding {
        let bindings = json(raw)?;
        if !bindings.is_null() {
            let Some(route) = config["id"].as_str().and_then(|id| bindings.get(id)) else {
                return Ok(false);
            };
            return Ok(cursor > route["after"].as_i64().unwrap_or(0)
                && (cursor > route["legacy_through"].as_i64().unwrap_or(0)
                    || matches(&route["confirmation"])));
        }
    }
    let legacy = config["all_monitors"] == true
        || config["monitor_ids"]
            .as_array()
            .is_some_and(|ids| ids.contains(&event["monitor_id"]));
    Ok(legacy && matches(&config["confirmation"]))
}

fn can_retry(db: &Connection, row: &Delivery) -> Result<bool> {
    let revision: Option<i64> = db
        .query_row(REVISION, [&row.channel], |r| r.get(0))
        .optional()?;
    let config = json(&row.config)?;
    if revision != Some(config["routing_revision"].as_i64().unwrap_or(0)) {
        return Ok(false);
    }
    if let Some(raw) = row.event.as_deref().filter(|s| !s.is_empty()) {
        let event = json(raw)?;
        let route: Option<String> = db
            .query_row(ROUTES, [event["monitor_id"].as_str()], |r| r.get(0))
            .optional()?;
        return subscribed(&config, &event, route.as_deref(), row.cursor.unwrap_or(0));
    }
    if let Some(monitor) = row.event_id.strip_prefix("started:") {
        return db.query_row(HAS_ROUTE, params![monitor, row.channel], |r| r.get(0));
    }
    Ok(true)
}

pub enum Outcome {
    Accepted,
    Rejected(String),
    Http(i64),
    Unknown,
}

pub fn receipt(outcome: Outcome, attempts: i64, started: f64) -> (&'static str, String, f64) {
    match outcome {
        Outcome::Accepted => ("accepted", String::new(), 0.),
        Outcome::Unknown => (
            "unknown",
            "请求结果未确认，请在接收端核对；未自动重发".into(),
            0.,
        ),
        Outcome::Rejected(reason) => (
            if attempts < 3 { "retry" } else { "failed" },
            reason,
            started + 60. * attempts as f64,
        ),
        Outcome::Http(code) => (
            if attempts < 3 && matches!(code, 429 | 502 | 503 | 504) {
                "retry"
            } else {
                "failed"
            },
            format!("接收端 HTTP 错误（{code}）"),
            started + 60. * attempts as f64,
        ),
    }
}

pub fn cancelled_retry() -> (&'static str, String, f64) {
    ("cancelled", "订阅已更改，已取消重试".into(), 0.)
}

pub fn finish(
    db: &mut Connection,
    row: &Delivery,
    outcome: Outcome,
    started: f64,
    updated: f64,
) -> Result<()> {
    let (mut status, mut message, mut due) = receipt(outcome, row.attempts, started);
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if status == "retry" && !can_retry(&tx, row)? {
        (status, message, due) = cancelled_retry();
    }
    tx.execute(RECEIPT, params![status, message, due, updated, row.id])?;
    tx.commit()
}

pub fn recover(db: &mut Connection, updated: f64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(INTERRUPTED, [])?;
    {
        let mut statement = tx.prepare(RETRIES)?;
        let mut rows = statement.query([])?;
        let mut cancel = Vec::new();
        while let Some(row) = rows.next()? {
            let config: Option<String> = row.get(1)?;
            let event: Option<String> = row.get(2)?;
            let active = match (
                config.as_deref().filter(|s| !s.is_empty()),
                event.as_deref().filter(|s| !s.is_empty()),
            ) {
                (Some(c), Some(e)) => subscribed(
                    &json(c)?,
                    &json(e)?,
                    row.get::<_, Option<String>>(3)?.as_deref(),
                    row.get(4)?,
                )?,
                _ => false,
            };
            if !active {
                cancel.push(row.get::<_, String>(0)?);
            }
        }
        for id in cancel {
            tx.execute(CANCEL_RETRY, params![updated, id])?;
        }
    }
    tx.commit()
}

/// Read at most 500 events per enabled channel. Commit cursor changes and all
/// newly owed messages together, including when the scanner already enqueued one.
pub fn collect<E>(
    db: &mut Connection,
    mut format: impl FnMut(&str) -> std::result::Result<(String, f64, String), E>,
) -> std::result::Result<(), E>
where
    E: From<rusqlite::Error>,
{
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let channels = tx
        .prepare(CHANNELS)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<Result<Vec<_>>>()?;
    {
        let mut events = tx.prepare(EVENTS)?;
        let mut enqueue = tx.prepare(ENQUEUE)?;
        for (config, cursor) in channels {
            let config = json(&config)?;
            if config["enabled"] != true {
                continue;
            }
            let channel = config["id"].as_str();
            let mut scanned = events.query([cursor])?;
            let mut last = cursor;
            while let Some(row) = scanned.next()? {
                last = row.get(0)?;
                let raw = row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?;
                let event = json(raw)?;
                let route: Option<String> = row.get(2)?;
                if subscribed(&config, &event, route.as_deref(), last)? {
                    let (id, now, message) = format(raw)?;
                    enqueue.execute(params![
                        id,
                        channel,
                        event["event_id"].as_str(),
                        message,
                        now
                    ])?;
                }
            }
            if last != cursor {
                tx.execute(ADVANCE, params![last, channel])?;
            }
        }
    }
    Ok(tx.commit()?)
}

/// Delivery budgets reset at midnight in Shanghai, regardless of the host zone.
pub fn budget_day(now: f64) -> Option<String> {
    if !now.is_finite() {
        return None;
    }
    let time =
        chrono::DateTime::from_timestamp_micros((now * 1_000_000.).round_ties_even() as i64)?;
    Some(
        time.with_timezone(&chrono_tz::Asia::Shanghai)
            .date_naive()
            .to_string(),
    )
}

fn form_field(out: &mut String, text: &str) {
    const HEX: &[u8] = b"0123456789ABCDEF";
    for byte in text.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            b if b.is_ascii_alphanumeric() => out.push(b as char),
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 15) as usize] as char);
            }
        }
    }
}

/// Keep the operator's field order, including the original position of any
/// extra field overridden by the generated title or body.
pub fn webhook_payload(fields: &[(String, String)], form: bool) -> serde_json::Result<Vec<u8>> {
    let mut out = String::new();
    if !form {
        out.push('{');
    }
    for (index, (key, value)) in fields.iter().enumerate() {
        if index != 0 {
            out.push_str(if form { "&" } else { ", " });
        }
        if form {
            form_field(&mut out, key);
            out.push('=');
            form_field(&mut out, value);
        } else {
            out.push_str(&serde_json::to_string(key)?);
            out.push_str(": ");
            out.push_str(&serde_json::to_string(value)?);
        }
    }
    if !form {
        out.push('}');
    }
    Ok(out.into_bytes())
}
