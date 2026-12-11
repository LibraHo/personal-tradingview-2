//! Preserve already-owed signals when an operator expands a delivery profile.
use crate::legacy_json::{self, Encoding};
use nas_market_storage::notification_message::{message, stamp, Notice};
use rusqlite::{params, Connection};
use serde_json::Value;

fn text<'a>(event: &'a Value, k: &str) -> Option<&'a str> {
    event.get(k).map_or(Some(""), Value::as_str)
}
fn preferred<'a>(event: &'a Value, k: &str, default: &str) -> Option<&'a str> {
    match event.get(k) {
        None | Some(Value::Null) => text(event, default),
        Some(Value::String(s)) if s.is_empty() => text(event, default),
        Some(v) => v.as_str(),
    }
}
fn timestamp(v: &Value) -> Option<String> {
    match v {
        Value::Null => Some("—".into()),
        Value::Bool(b) => Some(stamp(Some(if *b { 1. } else { 0. }), "—")),
        Value::Number(n) => {
            let seconds = n.as_f64();
            let raw = n.to_string();
            let fallback = if raw.contains(['e', 'E', '.']) {
                legacy_json::float(seconds?)?
            } else {
                raw
            };
            Some(stamp(seconds, &fallback))
        }
        Value::String(s) => {
            if s.contains('_') || !s.is_ascii() {
                return None;
            }
            Some(stamp(
                s.trim().parse().ok(),
                if s.is_empty() { "—" } else { s },
            ))
        }
        _ => None,
    }
}
fn format_event(e: &Value, origin: &str) -> Option<String> {
    let symbol = text(e, "symbol")?;
    let period = text(e, "period")?;
    let link = crate::scanner::chart_url(
        symbol,
        period,
        e["session_mode"].as_str().unwrap_or(""),
        origin,
    );
    let (title, body) = message(Notice {
        symbol,
        name: preferred(e, "name", "symbol")?,
        period,
        confirmed: e["confirmation"] == "confirmed",
        delayed: e["delivery_kind"] == "delayed",
        candle: &timestamp(&e["time"])?,
        detected: &timestamp(&e["detected_at"])?,
        monitor: preferred(e, "monitor_name", "monitor_id")?,
        event: text(e, "event_id")?,
        link: &link,
    });
    #[derive(serde::Serialize)]
    struct Message {
        title: String,
        body: String,
    }
    let raw = serde_json::value::to_raw_value(&Message { title, body }).ok()?;
    let mut out = String::new();
    legacy_json::encode(&raw, &mut out, 0, Encoding::Workspace)?;
    Some(out)
}

pub fn enqueue(
    db: &Connection,
    id: &str,
    cursor: i64,
    through: i64,
    origin: &str,
) -> rusqlite::Result<bool> {
    let raw: String = db.query_row(
        "SELECT payload FROM notification_channels WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let Ok(config) = serde_json::from_str(&raw) else {
        return Ok(false);
    };
    let mut events=db.prepare("SELECT e.cursor,e.payload,r.bindings FROM scan_events e
        LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id WHERE e.cursor>? AND e.cursor<=? ORDER BY e.cursor")?;
    let mut rows = events.query(params![cursor, through])?;
    let mut insert=db.prepare("INSERT OR IGNORE INTO notification_outbox(id,channel_id,event_id,message,status,created,updated)
        VALUES(?1,?2,?3,?4,'pending',?5,?5)")?;
    while let Some(row) = rows.next()? {
        let cursor: i64 = row.get(0)?;
        let raw: String = row.get(1)?;
        let bindings: Option<String> = row.get(2)?;
        let Ok(event) = serde_json::from_str(&raw) else {
            return Ok(false);
        };
        if nas_market_storage::notifications::subscribed(
            &config,
            &event,
            bindings.as_deref(),
            cursor,
        )? {
            let Some(stored) = format_event(&event, origin) else {
                return Ok(false);
            };
            let Some(event_id) = event["event_id"].as_str() else {
                return Ok(false);
            };
            let key = nas_market_trading::uuid_hex()
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            insert.execute(params![key, id, event_id, stored, crate::trade_http::now()])?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_routes::Action;
    #[test]
    fn expanding_transaction_rolls_back_earlier_deliveries_before_delegating_a_legacy_event() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("market.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE scan_events(cursor INTEGER PRIMARY KEY,monitor_id TEXT,payload TEXT);CREATE TABLE scan_monitors(id TEXT);INSERT INTO scan_monitors VALUES('m')").unwrap();
        let response=Action::Save(None).run(&path,br#"{"url":"https://offline.invalid","name":"display","enabled":true,"monitor_ids":["m"]}"#,"").unwrap().unwrap();
        let id = serde_json::from_str::<Value>(&response.json).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        for (i, t) in [(1, "1.2"), (2, "\"1_200\"")] {
            let raw = format!(
                r#"{{"event_id":"e{i}","time":{t},"symbol":"US.A+B","period":"5m","monitor_id":"m","confirmation":"confirmed"}}"#
            );
            db.execute("INSERT INTO scan_events VALUES(?,'m',?)", params![i, raw])
                .unwrap();
        }
        let save = || {
            Action::Save(Some(id.clone()))
                .run(
                    &path,
                    br#"{"name":"expanded","enabled":true,"all_monitors":true}"#,
                    "https://offline.invalid",
                )
                .unwrap()
        };
        assert!(save().is_none());
        let count = || {
            db.query_row("SELECT COUNT(*) FROM notification_outbox", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
        };
        assert_eq!(count(), 0);
        assert_eq!(
            db.query_row("SELECT cursor FROM notification_channels", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        db.execute(
            "UPDATE scan_events SET payload=json_set(payload,'$.time',1200) WHERE cursor=2",
            [],
        )
        .unwrap();
        assert_eq!(save().unwrap().code, 200);
        assert_eq!(count(), 2);
        let text: String = db
            .query_row(
                "SELECT message FROM notification_outbox WHERE event_id='e1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(text.contains("https://offline.invalid/chart?symbol=US.A%2BB&period=5m"));
        assert_eq!(save().unwrap().code, 200);
        assert_eq!(count(), 2);
    }
}
