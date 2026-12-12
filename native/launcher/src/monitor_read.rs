//! Monitor views are a snapshot of the journal, bindings and workspace. The
//! scheduler supplies only day classifications that are already in memory.
use crate::{
    broker_read::exchange,
    legacy_json::{json_bytes, stored},
};
use indexmap::IndexMap;
use nas_market_storage::monitor_schedule::{Day, Schedule};
use rusqlite::{types::Value as Sql, Connection, OpenFlags, OptionalExtension};
use serde_json::{
    json,
    value::{to_raw_value, RawValue},
    Value,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::SystemTime,
};

type Fields = IndexMap<String, Box<RawValue>>;
type Markets = BTreeSet<&'static str>;
const ROWS: &str = include_str!("../../storage/src/monitor_rows.sql");

fn decode(cell: Sql) -> Option<Value> {
    if cell == Sql::Null {
        return Some(Value::Null);
    }
    serde_json::from_slice(&json_bytes(cell)?).ok()
}

fn summary(cell: Sql) -> Option<Box<RawValue>> {
    let job = decode(cell)?;
    if job.is_null() || job.as_object()?.is_empty() {
        return to_raw_value(&()).ok();
    }
    let mut fields = IndexMap::new();
    for key in [
        "id",
        "status",
        "done",
        "total",
        "matched_count",
        "failure_count",
        "finished",
    ] {
        fields.insert(key, &job[key]);
    }
    to_raw_value(&fields).ok()
}

fn channels(db: &Connection) -> Option<Vec<Value>> {
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='notification_channels')",[], |r|r.get::<_,bool>(0)).ok()? {
        return Some(vec![]);
    }
    let mut select = db
        .prepare("SELECT payload FROM notification_channels ORDER BY rowid")
        .ok()?;
    let rows = select.query_map([], |r| r.get(0)).ok()?;
    rows.map(|cell| decode(cell.ok()?)).collect()
}

fn delivery(row: &Value, binding: &Value, channels: &[Value]) -> Option<(Vec<String>, usize)> {
    let mut ids = vec![];
    let mut count = 0;
    let legacy = binding.is_null();
    let live = row["plan"]["live"].as_bool().unwrap_or(true);
    for profile in channels {
        let id = profile["id"].as_str()?;
        let selected = if legacy {
            profile["all_monitors"] == true
                || profile["monitor_ids"].as_array()?.contains(&row["id"])
        } else {
            binding.as_object()?.contains_key(id)
        };
        if selected {
            ids.push(id.to_owned());
            if profile["enabled"] == true
                && (!legacy || live || profile["confirmation"] != "preview")
            {
                count += 1
            }
        }
    }
    Some((ids, count))
}

fn validity(row: &mut Value, now: f64) -> Option<&'static str> {
    if row["validity"].is_null() {
        row["validity"] = json!({"mode":"always"})
    }
    let validity = &row["validity"];
    let fields = validity.as_object()?.len();
    let status = match validity["mode"].as_str()? {
        "once"
            if fields == 1
                && row["triggered_event_id"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()) =>
        {
            "triggered"
        }
        "always" | "once" if fields == 1 => "active",
        "until" if fields == 2 => {
            let expires = validity["expires_at"]
                .as_i64()
                .filter(|n| (1..=253402271999).contains(n))?;
            if expires as f64 <= now {
                "expired"
            } else {
                "active"
            }
        }
        _ => return None,
    };
    if status != "active" {
        row["enabled"] = json!(false);
        row["next_run"] = json!(0);
        row["force_run"] = json!(false);
    }
    Some(status)
}

fn market(code: &str) -> &'static str {
    if code.starts_with("US.") {
        "US"
    } else {
        "CN"
    }
}

struct Group {
    id: String,
    markets: Markets,
}
fn groups(db: &Connection) -> Option<Vec<Group>> {
    let cell = db
        .query_row(
            "SELECT value FROM settings WHERE key='workspace'",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()?;
    let Some(cell) = cell else {
        return Some(vec![]);
    };
    let workspace = serde_json::from_slice(&json_bytes(cell)?).ok()?;
    crate::watchlists::groups(workspace, None)?
        .into_iter()
        .map(|group| {
            let id = serde_json::from_str(group.get("id")?.get()).ok()?;
            let codes: Vec<String> = match group.get("symbols") {
                Some(raw) => serde_json::from_str(raw.get()).ok()?,
                None => vec![],
            };
            Some(Group {
                id,
                markets: codes.iter().map(|s| market(s)).collect(),
            })
        })
        .collect()
}

fn markets(db: &Connection, row: &Value, saved: &mut Option<Vec<Group>>) -> Option<Markets> {
    if row["enabled"] != true {
        return Some(Markets::new());
    }
    if row["follow_watchlists"] == false && !row["targets"].is_null() {
        return row["targets"]
            .as_array()?
            .iter()
            .map(|t| Some(market(t["symbol"].as_str()?)))
            .collect();
    }
    let scope = &row["plan"]["scope"];
    match scope["market"].as_str() {
        Some("US") => return Some(["US"].into()),
        Some("CN") => return Some(["CN"].into()),
        Some(s) if !s.is_empty() => return None,
        _ => {}
    }
    let kind = scope["kind"].as_str().unwrap_or("all");
    if matches!(kind, "symbols" | "members") {
        if let Some(codes) = scope["symbols"].as_array().filter(|s| !s.is_empty()) {
            return codes.iter().map(|s| Some(market(s.as_str()?))).collect();
        }
        return Some(["US", "CN"].into());
    }
    if saved.is_none() {
        *saved = Some(groups(db)?)
    }
    let mut selected = Markets::new();
    for group in saved.as_ref()? {
        let include = match kind {
            "all" => true,
            "groups" => scope["groups"]
                .as_array()?
                .iter()
                .any(|v| v.as_str() == Some(&group.id)),
            "favorites" => group.id.ends_with(":radar-favorites"),
            _ => false,
        };
        if include {
            selected.extend(&group.markets)
        }
    }
    Some(selected)
}

struct View {
    items: Vec<(Fields, Schedule)>,
    days: BTreeSet<Day>,
    now: f64,
}

fn snapshot(db: &mut Connection, id: Option<&str>, now: f64) -> Option<View> {
    let tx = db.transaction().ok()?;
    let profiles = channels(&tx)?;
    let mut saved = None;
    let sql = format!(
        "{}{} ORDER BY m.updated DESC",
        ROWS,
        if id.is_some() { " WHERE m.id=?" } else { "" }
    );
    let mut statement = tx.prepare(&sql).ok()?;
    let mut rows = statement.query(rusqlite::params_from_iter(id)).ok()?;
    let mut items = vec![];
    let mut days = BTreeSet::new();
    while let Some(record) = rows.next().ok()? {
        let bytes = json_bytes(record.get(0).ok()?)?;
        // Preserve nested parameter and formula order in the wire representation.
        let mut fields: Fields = serde_json::from_slice(&bytes).ok()?;
        let mut row: Value = serde_json::from_slice(&bytes).ok()?;
        row.as_object()?;
        fields.insert("active_job".into(), summary(record.get(2).ok()?)?);
        fields.insert("last_completed_job".into(), summary(record.get(3).ok()?)?);
        let (ids, count) = delivery(&row, &decode(record.get(1).ok()?)?, &profiles)?;
        fields.insert("push_channel_ids".into(), to_raw_value(&ids).ok()?);
        fields.insert("push_channels".into(), to_raw_value(&count).ok()?);
        let status = validity(&mut row, now)?;
        fields.insert("validity".into(), to_raw_value(&row["validity"]).ok()?);
        fields.insert("validity_status".into(), to_raw_value(status).ok()?);
        if status != "active" {
            for key in ["enabled", "next_run", "force_run"] {
                fields.insert(key.into(), to_raw_value(&row[key]).ok()?);
            }
        }
        let schedule = Schedule::project(&row, &markets(&tx, &row, &mut saved)?, now)?;
        schedule.days(&mut days);
        items.push((fields, schedule));
    }
    Some(View { items, days, now })
}

impl View {
    fn encode(self, results: Vec<Option<String>>) -> Option<Vec<u8>> {
        if results.len() != self.days.len() {
            return None;
        }
        let calendar: BTreeMap<_, _> = self
            .days
            .into_iter()
            .zip(results)
            .filter_map(|(k, v)| Some((k, v?)))
            .collect();
        let rows = self
            .items
            .into_iter()
            .map(|(mut fields, schedule)| {
                fields.insert(
                    "schedule_state".into(),
                    to_raw_value(schedule.state(&calendar)).ok()?,
                );
                Some(fields)
            })
            .collect::<Option<Vec<_>>>()?;
        stored(Sql::Text(serde_json::to_string(&rows).ok()?), true).map(String::into_bytes)
    }
}

pub async fn read(db: &Path, socket: &Path, id: Option<String>) -> Option<Vec<u8>> {
    let path = db.to_owned();
    let view = tokio::task::spawn_blocking(move || {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        snapshot(
            &mut db,
            id.as_deref(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()?
                .as_secs_f64(),
        )
    })
    .await
    .ok()??;
    let days = if view.days.is_empty() {
        vec![]
    } else {
        let query = serde_json::to_vec(&("monitor_calendar", (&view.days, view.now))).ok()?;
        let (code, data) = exchange(&socket.with_file_name("scanner.sock"), &query)
            .await
            .ok()?;
        if code != 200 {
            return None;
        }
        serde_json::from_slice(&data).ok()?
    };
    tokio::task::spawn_blocking(move || view.encode(days))
        .await
        .ok()?
}

// No runner is cancelled by a pause. The scheduler observes these flags on its
// next tick. Never delegate a write after the update could have committed.
pub enum Toggle {
    Updated,
    Rejected(crate::http_reply::Reply),
    Unsupported,
    Failed,
}

fn toggle_locked(db: &mut Connection, id: &str, enabled: bool) -> rusqlite::Result<Toggle> {
    use crate::http_reply::Reply;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(cell) = tx
        .query_row("SELECT payload FROM scan_monitors WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?
    else {
        return Ok(Toggle::Rejected(Reply::detail(404, "记录不存在")));
    };
    let Some(mut row) = decode(cell).filter(Value::is_object) else {
        return Ok(Toggle::Unsupported);
    };
    let Ok(now) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) else {
        return Ok(Toggle::Failed);
    };
    let now = now.as_secs_f64();
    match validity(&mut row, now) {
        None => return Ok(Toggle::Unsupported),
        Some("active") => {}
        _ if enabled => {
            return Ok(Toggle::Rejected(Reply::detail(
                409,
                "此监控已失效，请先修改有效期",
            )))
        }
        _ => {}
    }
    let changes = json!({"enabled":enabled,"next_run":0,"force_run":enabled,"updated":now});
    if tx.execute(
        "UPDATE scan_monitors SET payload=json_patch(payload,?),updated=? WHERE id=?",
        rusqlite::params![changes.to_string(), now, id],
    )? != 1
    {
        return Ok(Toggle::Rejected(Reply::detail(404, "记录不存在")));
    }
    tx.commit()?;
    Ok(Toggle::Updated)
}

pub async fn toggle(db: &Path, id: &str, enabled: bool) -> Toggle {
    let path = db.to_owned();
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        toggle_locked(&mut db, &id, enabled)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(Toggle::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../../storage/src/scan_schema.sql"))
            .unwrap();
        db.execute_batch(include_str!("../../storage/src/scan_queue_schema.sql"))
            .unwrap();
        db.execute_batch(include_str!("../../../app/notification_schema.sql"))
            .unwrap();
        db.execute_batch(r#"
        CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT);
        INSERT INTO settings VALUES ('workspace','{"groups":[{"id":"g","symbols":["US.AAPL"]}]}');
        INSERT INTO scan_monitors VALUES
        ('m','{"id":"m","enabled":true,"plan":{"scope":{"kind":"groups","groups":["US:g"]},"live":false}}',10),
        ('x','{"id":"x","enabled":true,"plan":{},"validity":{"mode":"once"},"triggered_event_id":"e"}',9);
        INSERT INTO scan_job_history(id,status,created,payload) VALUES
        ('a','running',3,'{"monitor_id":"m","id":"a","done":4}'),
        ('p','completed',2,'{"monitor_id":"m","id":"p","finished":4}');
        INSERT INTO notification_channels(id,payload,secret,cursor) VALUES
        ('chat','{"id":"chat","enabled":true,"all_monitors":true,"confirmation":"preview"}','{}',0);
        INSERT INTO monitor_push_routes VALUES('x','{"chat":{"after":0}}');
        "#).unwrap();
        db
    }
    #[test]
    fn reads_summary_and_day_from_one_snapshot() {
        let mut db = fixture();
        // 14:30 New York time on a half day. The default regular session has ended.
        let view = snapshot(&mut db, None, 1751567400.).unwrap();
        assert_eq!(view.days, BTreeSet::from([("US", "2025-07-03".into())]));
        let rows: Value =
            serde_json::from_slice(&view.encode(vec![Some("MORNING".into())]).unwrap()).unwrap();
        assert_eq!(rows[0]["active_job"]["done"], 4);
        assert_eq!(rows[0]["last_completed_job"]["id"], "p");
        assert_eq!(rows[0]["push_channels"], 0);
        assert_eq!(rows[0]["schedule_state"], "outside_session");
        assert_eq!(rows[1]["push_channels"], 1);
        assert_eq!(rows[1]["validity_status"], "triggered");
        assert_eq!(rows[1]["schedule_state"], "paused");
        assert_eq!(rows[1]["enabled"], false);
        let view = snapshot(&mut db, Some("m"), 1751553000.).unwrap();
        let rows: Value = serde_json::from_slice(&view.encode(vec![None]).unwrap()).unwrap();
        assert_eq!(rows[0]["schedule_state"], "calendar_pending");
    }
    #[test]
    fn toggle_keeps_terminal_monitor_stopped_and_updates_only_run_flags() {
        let mut db = fixture();
        assert!(
            matches!(toggle_locked(&mut db,"x",true).unwrap(),Toggle::Rejected(r) if r.code==409)
        );
        assert!(
            matches!(toggle_locked(&mut db,"missing",true).unwrap(),Toggle::Rejected(r) if r.code==404)
        );
        for enabled in [false, true] {
            assert!(matches!(
                toggle_locked(&mut db, "m", enabled).unwrap(),
                Toggle::Updated
            ));
            let payload: String = db
                .query_row("SELECT payload FROM scan_monitors WHERE id='m'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let row: Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(row["enabled"], enabled);
            assert_eq!(row["force_run"], enabled);
            assert_eq!(row["next_run"], 0);
            assert_eq!(row["plan"]["scope"]["groups"][0], "US:g");
        }
    }
}
