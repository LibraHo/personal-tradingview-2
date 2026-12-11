//! Operator notification configuration and queue records. The scanner projection
//! exposes only the three fields used to select a delivery profile.
use crate::{
    drawing_value::{Object, Value},
    http_reply::Reply,
    legacy_json::{json_bytes, stored},
};
use hyper::Method;
use rusqlite::{params, types::Value as Sql, Connection, TransactionBehavior};
use std::path::Path;

const SCHEMA: &str = include_str!("../../../app/notification_schema.sql");
const TEST_MESSAGE: &str = r#"{"title": "NAS Market · 通知测试", "body": "这是你在 NAS Market 设置页发起的测试消息。收到后即可启用所选监控的通知。"}"#;

fn object(cell: Sql) -> Option<Object> {
    let bytes = json_bytes(cell)?;
    match Value::parse(serde_json::from_slice(&bytes).ok()?)? {
        Value::Object(obj) => Some(obj),
        _ => None,
    }
}

fn reply(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Option<Reply> {
    let result: Object = fields.into_iter().map(|(k, v)| (k.into(), v)).collect();
    let json = stored(Sql::Text(serde_json::to_string(&result).ok()?), true)?;
    Some(Reply { code: 200, json })
}

pub fn choices(db: &Connection) -> rusqlite::Result<Option<Reply>> {
    let mut items = Vec::new();
    if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='notification_channels')", [], |r| r.get::<_,bool>(0))? {
        let mut statement = db.prepare("SELECT payload FROM notification_channels ORDER BY rowid")?;
        for row in statement.query_map([], |r| r.get(0))? {
            let Some(mut source) = object(row?) else { return Ok(None) };
            let mut choice = Object::new();
            for key in ["id","name","enabled"] {
                let Some(v) = source.shift_remove(key) else { return Ok(None) };
                choice.insert(key.into(),v);
            }
            items.push(Value::Object(choice));
        }
    }
    Ok(reply([("items", Value::List(items))]))
}

fn channels(db: &Connection, profiles: bool) -> rusqlite::Result<Option<Value>> {
    let mut statement =
        db.prepare("SELECT payload,secret FROM notification_channels ORDER BY rowid")?;
    let mut channels = Vec::new();
    for row in statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (payload, secret) = row?;
        let (Some(mut channel), Some(credentials)) = (object(payload), object(secret)) else {
            return Ok(None);
        };
        channel.shift_remove("routing_revision");
        for (src, dest) in [("url", "has_url"), ("headers", "has_headers")] {
            let Some(v) = credentials.get(src) else {
                return Ok(None);
            };
            channel.insert(dest.into(), Value::Bool(v.truth()));
        }
        if profiles {
            for key in ["monitor_ids", "all_monitors", "confirmation"] {
                channel.shift_remove(key);
            }
        }
        channels.push(Value::Object(channel));
    }
    Ok(Some(Value::List(channels)))
}

fn monitors(db: &Connection) -> rusqlite::Result<Option<Value>> {
    let mut statement = db.prepare("SELECT payload FROM scan_monitors")?;
    let mut monitors = Vec::new();
    for row in statement.query_map([], |r| r.get(0))? {
        let Some(mut source) = object(row?) else {
            return Ok(None);
        };
        let mut item = Object::new();
        for key in ["id", "name", "enabled", "interval_seconds", "schedule"] {
            item.insert(key.into(), source.shift_remove(key).unwrap_or(Value::Null));
        }
        monitors.push(Value::Object(item));
    }
    Ok(Some(Value::List(monitors)))
}

fn records(db: &Connection) -> rusqlite::Result<Option<Value>> {
    let keys = [
        "id",
        "channel_id",
        "event_id",
        "status",
        "attempts",
        "created",
        "updated",
        "error",
    ];
    let mut statement = db.prepare(
        "SELECT id,channel_id,event_id,status,attempts,created,updated,error
        FROM notification_outbox ORDER BY created DESC LIMIT 100",
    )?;
    let mut records = Vec::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let mut record = Object::new();
        for (index, key) in keys.iter().enumerate() {
            let value = match row.get(index)? {
                Sql::Null => Value::Null,
                Sql::Text(s) => Value::String(s),
                Sql::Integer(i) => {
                    Value::Number(serde_json::value::to_raw_value(&i).expect("integer is JSON"))
                }
                Sql::Real(f) if f.is_finite() => Value::Number(
                    serde_json::value::to_raw_value(&f).expect("finite float is JSON"),
                ),
                _ => return Ok(None),
            };
            record.insert((*key).into(), value);
        }
        records.push(Value::Object(record));
    }
    Ok(Some(Value::List(records)))
}

pub enum Action {
    Read,
    Profiles,
    Save(Option<String>),
    Delete(String),
    Test(String),
}
impl Action {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let suffix = path.strip_prefix("/api/trade/notifications")?;
        match (method, suffix) {
            (&Method::GET, "") => Some(Self::Read),
            (&Method::POST, "/channels") => Some(Self::Save(None)),
            (&Method::GET, "/profiles") => Some(Self::Profiles),
            _ => {
                let tail = suffix.strip_prefix("/channels/")?;
                let (id, action) = tail.split_once('/').unwrap_or((tail, ""));
                if id.is_empty() {
                    return None;
                }
                match (method, action) {
                    (&Method::PUT, "") if !tail.ends_with('/') => Some(Self::Save(Some(id.into()))),
                    (&Method::DELETE, "") if !tail.ends_with('/') => Some(Self::Delete(id.into())),
                    (&Method::POST, "test") => Some(Self::Test(id.into())),
                    _ => None,
                }
            }
        }
    }
    pub fn run(self, path: &Path, bytes: &[u8], origin: &str) -> rusqlite::Result<Option<Reply>> {
        let input = if matches!(self, Self::Save(_)) {
            let Some(input) = crate::notification_edits::parse(bytes) else {
                return Ok(None);
            };
            Some(input)
        } else {
            None
        };
        let mut db =
            Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.execute_batch(SCHEMA)?;
        let behavior = if matches!(self, Self::Read | Self::Profiles) {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        };
        let tx = db.transaction_with_behavior(behavior)?;
        let missing = || Reply::detail(404, "通知渠道不存在");
        let answer = match self {
            Self::Read | Self::Profiles => {
                let profiles = matches!(self, Self::Profiles);
                let Some(channels) = channels(&tx, profiles)? else {
                    return Ok(None);
                };
                let mut fields = vec![("channels", channels)];
                if !profiles {
                    let Some(monitors) = monitors(&tx)? else {
                        return Ok(None);
                    };
                    fields.push(("monitors", monitors));
                }
                let Some(records) = records(&tx)? else {
                    return Ok(None);
                };
                fields.push(("records", records));
                reply(fields)
            }
            Self::Save(id) => crate::notification_edits::save(
                &tx,
                id.as_deref(),
                input.expect("parsed save request"),
                origin,
            )?,
            Self::Delete(id) => {
                if tx.execute("DELETE FROM notification_channels WHERE id=?", [&id])? == 0 {
                    Some(missing())
                } else {
                    tx.execute("UPDATE notification_outbox SET status='cancelled',updated=? WHERE channel_id=? AND status IN ('pending','retry')", params![crate::trade_http::now(),id])?;
                    reply([("ok", Value::Bool(true))])
                }
            }
            Self::Test(id) => {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM notification_channels WHERE id=?)",
                    [&id],
                    |r| r.get(0),
                )?;
                if !exists {
                    Some(missing())
                } else {
                    let recent:bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM notification_outbox WHERE channel_id=? AND event_id LIKE 'test:%' AND (created>? OR status IN ('pending','retry','sending')))",params![id,crate::trade_http::now()-30.],|r|r.get(0))?;
                    if recent {
                        Some(Reply::detail(422, "测试已排队或刚刚发送，请稍后查看记录"))
                    } else {
                        let fresh_id = || {
                            nas_market_trading::uuid_hex()
                                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
                        };
                        let event = format!("test:{}", fresh_id()?);
                        let ident = fresh_id()?;
                        let now = crate::trade_http::now();
                        tx.execute("INSERT OR IGNORE INTO notification_outbox(id,channel_id,event_id,message,status,created,updated) VALUES(?,?,?,?,'pending',?,?)",params![ident,id,event,TEST_MESSAGE,now,now])?;
                        reply([
                            ("id", Value::String(ident)),
                            ("status", Value::string("pending")),
                        ])
                    }
                }
            }
        };
        if answer.is_some() {
            tx.commit()?;
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    #[test]
    fn simultaneous_test_clicks_create_one_delivery_and_delete_only_cancels_waiting_rows() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("market.db");
        let db = Connection::open(&file).unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute("INSERT INTO notification_channels(id,payload,secret,cursor) VALUES('demo','{}','{}',0)",[]).unwrap();
        let gate = Arc::new(Barrier::new(4));
        let mut workers = Vec::new();
        for _ in 0..4 {
            let file = file.clone();
            let gate = gate.clone();
            workers.push(std::thread::spawn(move || {
                gate.wait();
                Action::Test("demo".into())
                    .run(&file, &[], "")
                    .unwrap()
                    .unwrap()
                    .code
            }));
        }
        let mut statuses: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        statuses.sort();
        assert_eq!(statuses, [200, 422, 422, 422]);
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM notification_outbox", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        db.execute("UPDATE notification_outbox SET status='sent',created=1", [])
            .unwrap();
        assert_eq!(
            Action::Test("demo".into())
                .run(&file, &[], "")
                .unwrap()
                .unwrap()
                .code,
            200
        );
        assert_eq!(
            Action::Delete("demo".into())
                .run(&file, &[], "")
                .unwrap()
                .unwrap()
                .code,
            200
        );
        let mut q = db
            .prepare("SELECT status FROM notification_outbox ORDER BY created")
            .unwrap();
        assert_eq!(
            q.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap(),
            ["sent", "cancelled"]
        );
        assert_eq!(
            Action::Test("demo".into())
                .run(&file, &[], "")
                .unwrap()
                .unwrap()
                .code,
            404
        );
    }
}
