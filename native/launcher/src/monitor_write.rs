//! Browser and scoped API mutations that do not own a running task.
use crate::{
    http_reply::Reply,
    legacy_json::{encode, Encoding},
    monitor_read::{channels, decode, validity},
    trade_http::now,
};
use indexmap::IndexMap;
use nas_market_storage::monitor_schedule::{normalize_schedule, normalize_windows};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::{
    json,
    value::{to_raw_value, RawValue},
    Value,
};
use std::{path::Path, time::SystemTime};

mod create;

type Fields = IndexMap<String, Box<RawValue>>;
// No runner is cancelled by a pause. The scheduler observes these flags on its
// next tick. Never delegate a write after the update could have committed.
pub enum Outcome {
    Created(String),
    Deleted,
    NeedsRunner,
    Updated,
    Rejected(crate::http_reply::Reply),
    Unsupported,
    Failed,
}

pub(super) fn toggle_locked(
    db: &mut Connection,
    id: &str,
    enabled: bool,
) -> rusqlite::Result<Outcome> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let Some(cell) = tx
        .query_row("SELECT payload FROM scan_monitors WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?
    else {
        return Ok(Outcome::Rejected(Reply::detail(404, "记录不存在")));
    };
    let Some(mut row) = decode(cell).filter(Value::is_object) else {
        return Ok(Outcome::Unsupported);
    };
    let Ok(now) = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) else {
        return Ok(Outcome::Failed);
    };
    let now = now.as_secs_f64();
    match validity(&mut row, now) {
        None => return Ok(Outcome::Unsupported),
        Some("active") => {}
        _ if enabled => {
            return Ok(Outcome::Rejected(Reply::detail(
                409,
                "此监控已失效，请先修改有效期",
            )))
        }
        _ => {}
    }
    let mut changes = json!({"enabled":enabled,"next_run":0,"force_run":enabled,"updated":now});
    if row["news_trigger"] == true && row["enabled"] != enabled {
        changes["news_revision"] = Value::Null;
    }
    if tx.execute(
        "UPDATE scan_monitors SET payload=json_patch(payload,?),updated=? WHERE id=?",
        rusqlite::params![changes.to_string(), now, id],
    )? != 1
    {
        return Ok(Outcome::Rejected(Reply::detail(404, "记录不存在")));
    }
    tx.commit()?;
    Ok(Outcome::Updated)
}

pub enum Change {
    Create(bytes::Bytes, bool),
    Delete,
    Enable(bool),
    Edit(bytes::Bytes),
}
impl From<rusqlite::Error> for Outcome {
    fn from(_: rusqlite::Error) -> Self {
        Self::Failed
    }
}
fn reject(status: u16, msg: &str) -> Outcome {
    Outcome::Rejected(Reply::detail(status, msg))
}
fn raw(v: impl serde::Serialize) -> Box<RawValue> {
    to_raw_value(&v).expect("serializable monitor field")
}

// Existing subscriptions keep their signal cursor. Newly selected profiles start
// at the journal tail. Legacy subscribers also retain the old confirmation filter.
fn bind(db: &Connection, id: &str, ids: &Value) -> Result<Vec<String>, Outcome> {
    let ids = ids
        .as_array()
        .ok_or_else(|| reject(422, "推送方案列表无效"))?;
    let profiles = channels(db).ok_or(Outcome::Failed)?;
    let previous: Option<String> = db
        .query_row(
            "SELECT bindings FROM monitor_push_routes WHERE monitor_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let old: Fields = match &previous {
        None => Fields::new(),
        Some(data) => serde_json::from_str(data).map_err(|_| Outcome::Unsupported)?,
    };
    let cursor: i64 = db.query_row("SELECT coalesce(max(cursor),0) FROM scan_events", [], |r| {
        r.get(0)
    })?;
    let mut bindings = Fields::new();
    for key in ids {
        let profile = profiles
            .iter()
            .find(|p| p["id"] == *key)
            .ok_or_else(|| reject(422, "推送方案已删除，请重新选择"))?;
        let key = key.as_str().ok_or(Outcome::Unsupported)?;
        if bindings.contains_key(key) {
            continue;
        }
        let rule = if let Some(saved) = old.get(key) {
            saved.clone()
        } else if previous.is_none()
            && (profile["all_monitors"] == true
                || profile["monitor_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|v| v == id)))
        {
            raw(json!({"after":0,"legacy_through":cursor,"confirmation":profile["confirmation"]}))
        } else {
            raw(json!({"after":cursor}))
        };
        bindings.insert(key.into(), rule);
    }
    let active = bindings
        .keys()
        .filter(|key| {
            profiles
                .iter()
                .any(|p| p["id"] == key.as_str() && p["enabled"] == true)
        })
        .cloned()
        .collect();
    let payload = raw(bindings);
    db.execute(
        "INSERT OR REPLACE INTO monitor_push_routes VALUES(?,?)",
        params![id, payload.get()],
    )?;
    if !profiles.is_empty() {
        db.execute(
            "UPDATE notification_outbox SET status='cancelled',updated=?
          WHERE status IN ('pending','retry') AND channel_id NOT IN (SELECT key FROM json_each(?))
          AND (event_id=? OR event_id IN (SELECT event_id FROM scan_events WHERE monitor_id=?))",
            params![now(), payload.get(), format!("started:{id}"), id],
        )?;
    }
    Ok(active)
}

fn edit_locked(db: &mut Connection, id: &str, body: &[u8]) -> Result<(), Outcome> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let missing = || reject(404, "记录不存在");
    let saved: String = tx
        .query_row("SELECT payload FROM scan_monitors WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(missing)?;
    let mut before: Value = serde_json::from_str(&saved).map_err(|_| Outcome::Unsupported)?;
    let mut patch = crate::monitor_input::edit(body, &before).ok_or(Outcome::Unsupported)?;
    let mut fields: Fields = serde_json::from_str(&saved).map_err(|_| Outcome::Unsupported)?;
    let mut values: Value = serde_json::from_slice(body).map_err(|_| Outcome::Unsupported)?;
    if before["news_trigger"] == true {
        if patch
            .keys()
            .any(|k| !matches!(k.as_str(), "enabled" | "push_channel_ids"))
        {
            return Err(reject(422, "新闻监控跟随缓存更新，仅支持开关和推送渠道"));
        }
        if patch.contains_key("enabled") && before["enabled"] != values["enabled"] {
            fields.shift_remove("news_revision");
        }
    }
    let stamp = now();
    let terminal = validity(&mut before, stamp).ok_or(Outcome::Unsupported)? != "active";
    if terminal {
        for key in ["enabled", "next_run", "force_run"] {
            fields.insert(key.into(), raw(&before[key]));
        }
    }
    let renewed = patch.contains_key("validity") && values["validity"] != before["validity"];
    if renewed {
        if values["validity"]["expires_at"]
            .as_f64()
            .is_some_and(|end| end <= stamp)
        {
            return Err(reject(422, "截止时间须晚于当前时间"));
        }
        fields.insert(
            "validity_revision".into(),
            raw(nas_market_trading::uuid_hex().map_err(|_| Outcome::Failed)?),
        );
        fields.shift_remove("triggered_event_id");
        fields.shift_remove("triggered_at");
    }
    if terminal && !renewed && values["enabled"] == true {
        return Err(reject(409, "此监控已失效，请先修改有效期"));
    }
    if patch.shift_remove("push_channel_ids").is_some() {
        bind(&tx, id, &values["push_channel_ids"])?;
    }
    let plan_changed = patch.contains_key("plan_id");
    if plan_changed {
        let key = values["plan_id"].as_str().ok_or(Outcome::Unsupported)?;
        let plan: String = tx
            .query_row("SELECT payload FROM scan_plans WHERE id=?", [key], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(missing)?;
        let data: Fields = serde_json::from_str(&plan).map_err(|_| Outcome::Unsupported)?;
        fields.insert(
            "plan_version".into(),
            data.get("version").ok_or(Outcome::Unsupported)?.clone(),
        );
        fields.insert("plan".into(), raw(data));
    }
    if plan_changed || (terminal && renewed) {
        fields.insert(
            "activated_at".into(),
            raw(if plan_changed { now() } else { stamp }),
        );
        tx.execute("DELETE FROM scan_checkpoints WHERE monitor_id=?", [id])?;
    }
    let follows = before["follow_watchlists"].as_bool().unwrap_or(true);
    if plan_changed
        || values["follow_watchlists"]
            .as_bool()
            .is_some_and(|f| f != follows)
    {
        for key in ["targets", "frozen_boards", "scope_snapshot"] {
            fields.shift_remove(key);
        }
    }
    for (name, normalize) in [
        (
            "session_windows",
            normalize_windows as fn(&Value) -> Option<Value>,
        ),
        ("schedule", normalize_schedule),
    ] {
        if patch.contains_key(name) {
            values[name] = normalize(&values[name]).ok_or(Outcome::Unsupported)?;
            patch.insert(name.into(), raw(&values[name]));
        }
    }
    if ["enabled", "schedule", "session_windows"]
        .iter()
        .any(|&k| patch.contains_key(k) && before[k] != values[k])
    {
        fields.insert("interval_changed_at".into(), raw(stamp));
    }
    if [
        "session_windows",
        "schedule",
        "interval_seconds",
        "plan_id",
        "trading_only",
    ]
    .iter()
    .any(|&k| patch.contains_key(k))
    {
        fields.insert("next_run".into(), raw(0));
        fields.shift_remove("last_schedule_slot");
        fields.shift_remove("schedule_retry_after");
    }
    fields.extend(patch);
    let updated = now();
    fields.insert("updated".into(), raw(updated));
    let mut payload = String::new();
    encode(&raw(fields), &mut payload, 0, Encoding::Workspace).ok_or(Outcome::Unsupported)?;
    tx.execute(
        "UPDATE scan_monitors SET payload=?,updated=? WHERE id=?",
        params![payload, updated, id],
    )?;
    tx.commit()?;
    Ok(())
}

// Decide under the same lock used by job submission. A live or paused job
// requires scheduler cancellation. In that case release the lock without writing.
fn delete_idle(db: &mut Connection, id: &str) -> Result<(), Outcome> {
    use nas_market_storage::scan_checkpoint::{delete_monitor, Removal};
    match delete_monitor(db, id, now(), false)? {
        Removal::Removed(_) => Ok(()),
        Removal::NeedsRunner => Err(Outcome::NeedsRunner),
        Removal::Missing => Err(reject(404, "记录不存在")),
        Removal::Unsupported => Err(Outcome::Unsupported),
    }
}

pub async fn apply(db: &Path, id: &str, change: Change) -> Outcome {
    let path = db.to_owned();
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        match change {
            Change::Create(bytes, stock) => Ok(match create::insert(&mut db, &bytes, stock) {
                Ok(id) => Outcome::Created(id),
                Err(result) => result,
            }),
            Change::Delete => Ok(match delete_idle(&mut db, &id) {
                Ok(()) => Outcome::Deleted,
                Err(reason) => reason,
            }),
            Change::Enable(enabled) => toggle_locked(&mut db, &id, enabled),
            Change::Edit(bytes) => Ok(match edit_locked(&mut db, &id, &bytes) {
                Ok(()) => Outcome::Updated,
                Err(result) => result,
            }),
        }
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(Outcome::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor_read::tests::fixture;
    #[test]
    fn toggle_keeps_terminal_monitor_stopped_and_updates_only_run_flags() {
        let mut db = fixture();
        assert!(
            matches!(toggle_locked(&mut db,"x",true).unwrap(),Outcome::Rejected(r) if r.code==409)
        );
        assert!(
            matches!(toggle_locked(&mut db,"missing",true).unwrap(),Outcome::Rejected(r) if r.code==404)
        );
        for enabled in [false, true] {
            assert!(matches!(
                toggle_locked(&mut db, "m", enabled).unwrap(),
                Outcome::Updated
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

    #[test]
    fn delete_is_idempotent_and_defers_live_tasks() {
        let mut db = fixture();
        assert!(matches!(
            delete_idle(&mut db, "m"),
            Err(Outcome::NeedsRunner)
        ));
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM scan_monitors WHERE id='m'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        for _ in 0..2 {
            assert!(delete_idle(&mut db, "x").is_ok())
        }
        assert_eq!(
            db.query_row(
                "SELECT bindings FROM monitor_push_routes WHERE monitor_id='x'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "{}"
        );
    }
    #[test]
    fn active_delete_commits_history_and_pending_results_together() {
        use nas_market_storage::scan_checkpoint::{delete_monitor, Removal};
        let mut db = fixture();
        db.execute_batch(r#"
        INSERT INTO scan_jobs VALUES('a','{"id":"a","monitor_id":"m","created":3,"status":"running","results":[],"failures":[]}',4);
        INSERT INTO scan_job_pending_results VALUES('a',4,'{"symbol":"US.A","status":"failed"}');
        INSERT INTO notification_outbox(id,channel_id,event_id,message,status,created,updated)
          VALUES('msg','chat','started:m','{}','pending',1,1);
        CREATE TRIGGER abort_history BEFORE INSERT ON scan_job_history BEGIN SELECT RAISE(ABORT,'test rollback'); END;
        "#).unwrap();
        assert!(delete_monitor(&mut db, "m", 5., true).is_err());
        let state = |db: &Connection| {
            db.query_row("SELECT (SELECT count(*) FROM scan_monitors WHERE id='m'),
            (SELECT count(*) FROM scan_job_pending_results),status FROM notification_outbox WHERE id='msg'",[],
            |r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?))).unwrap()
        };
        assert_eq!(state(&db), (1, 1, "pending".into()));
        db.execute_batch("DROP TRIGGER abort_history").unwrap();
        assert!(
            matches!(delete_monitor(&mut db,"m",6.,true).unwrap(),Removal::Removed(ids) if ids==["a"])
        );
        assert_eq!(state(&db), (0, 0, "cancelled".into()));
        let (job, history): (String, String) = db
            .query_row(nas_market_storage::jobs::CHECKPOINT, ["a"], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let job: Value = serde_json::from_str(&job).unwrap();
        let history: Value = serde_json::from_str(&history).unwrap();
        assert_eq!(history["failure_count"], 1);
        assert_eq!(history["status"], "cancelled");
        assert_eq!(job["controls"][0]["reason"], "monitor_deleted");
        assert_eq!(job["failures"][0]["symbol"], "US.A");
    }

    #[test]
    fn editing_plan_and_delivery_is_atomic() {
        let mut db = fixture();
        db.execute_batch(r#"
        UPDATE scan_monitors SET payload=json_patch(payload,'{"plan_id":"old","targets":[],"last_schedule_slot":80}') WHERE id='x';
        INSERT INTO scan_plans VALUES('new',7,'{"id":"new","version":7}',1);
        INSERT INTO scan_checkpoints VALUES('x','US.A','1d','{}');
        INSERT INTO notification_outbox(id,channel_id,event_id,message,status,created,updated)
          VALUES('msg','chat','started:x','{}','pending',1,1);
        "#).unwrap();
        let status = |db: &Connection| {
            db.query_row("SELECT status FROM notification_outbox", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        };
        // A failure after changing delivery bindings must leave the old subscription intact.
        let bad = br#"{"plan_id":"missing","push_channel_ids":[]}"#;
        assert!(matches!(edit_locked(&mut db,"x",bad),Err(Outcome::Rejected(r)) if r.code==404));
        assert_eq!(status(&db), "pending");
        let good=br#"{"plan_id":"new","validity":{"mode":"always"},"enabled":true,"push_channel_ids":[],
          "schedule":{"kind":"daily","times":["16:00","09:30","16:00"]},
          "session_windows":{"US":[{"start":"20:00","end":"04:00"},{"start":"09:30","end":"16:00"}]}}"#;
        assert!(edit_locked(&mut db, "x", good).is_ok());
        let text: String = db
            .query_row("SELECT payload FROM scan_monitors WHERE id='x'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let result: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(result["plan_version"], 7);
        assert_eq!(result["enabled"], true);
        assert_eq!(result["schedule"]["times"], json!(["09:30", "16:00"]));
        assert_eq!(result["session_windows"]["US"][0]["start"], "09:30");
        for key in ["targets", "triggered_event_id", "last_schedule_slot"] {
            assert!(result.get(key).is_none())
        }
        assert_eq!(status(&db), "cancelled");
        assert_eq!(
            db.query_row("SELECT count(*) FROM scan_checkpoints", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
