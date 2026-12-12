//! Local-only fill. Select the provider inside the same transaction that claims
//! the request ID, so a concurrent settings edit cannot send a request twice.
use crate::{
    http_reply::Reply,
    legacy_json::{self, Encoding},
};
use nas_market_storage::{
    ledger, ledger_instrument,
    plan_fill::{self, Claim},
    plan_suggestions,
};
use rusqlite::Connection;
use serde_json::{Map, Value};
use std::{path::Path, time::SystemTime};

fn stamp() -> rusqlite::Result<String> {
    Ok(chrono::DateTime::<chrono::Utc>::from(SystemTime::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, false))
}

fn server() -> rusqlite::Result<[String; 4]> {
    let remote = ["OPENCLAW_BASE_URL", "OPENCLAW_GATEWAY_TOKEN"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.to_string_lossy().trim().is_empty()));
    let provider = if remote { "openclaw" } else { "local" };
    Ok([provider.into(), String::new(), String::new(), String::new()])
}

pub fn run(
    path: &Path,
    db: &mut Connection,
    market: &str,
    data: Map<String, Value>,
) -> Option<rusqlite::Result<Option<Reply>>> {
    let body = crate::plan_model::autofill(&data)?;
    let symbol = body["symbol"].as_str()?;
    let id = body["request_id"].as_str()?;
    let error = if !ledger_instrument::symbol(symbol, market) {
        Some("请填写当前市场的标的代码")
    } else if market != "CN" && body["details"]["strategy"] == "limit_up" {
        Some("打板条件仅适用于 A 股")
    } else {
        None
    };
    // Finish preparing the reply before any write. After a successful claim
    // this route must never fall through to another implementation.
    let (reply, status) = if let Some(message) = error {
        (
            Reply::detail(422, &format!("{message} · 请求编号 {id}")),
            "failed",
        )
    } else {
        let mut suggestion = plan_suggestions::suggest(
            market,
            &body,
            body["last_close"].as_f64(),
            plan_suggestions::blanks(&body),
            true,
        )?;
        if let Some(note) = suggestion.fields.get_mut("exit_note") {
            if let Some(updated) =
                plan_suggestions::exit_note(note.as_str()?, suggestion.settlement)
            {
                *note = Value::String(updated);
            }
        }
        let fields = serde_json::value::to_raw_value(&suggestion.fields).ok()?;
        let mut json = String::from(r#"{"source":"local","fields":"#);
        legacy_json::encode(&fields, &mut json, 0, Encoding::SettingResponse)?;
        json.push_str(&format!(r#","coverage":[],"request_id":"{id}"}}"#));
        (Reply { code: 200, json }, "success")
    };
    Some(ledger::ensure_schema(db).and_then(|_| {
        match plan_fill::claim(path, 10000, market, symbol, id, true, server, stamp)?? {
            Claim::Legacy => return Ok(None),
            Claim::Duplicate => {
                return Ok(Some(Reply::detail(
                    409,
                    "填表请求编号已存在，请查看填表记录",
                )))
            }
            Claim::Started(_) => {}
        }
        plan_fill::finish(
            path,
            10000,
            id,
            status,
            "local",
            error.unwrap_or_default(),
            stamp,
        )??;
        Ok(Some(reply))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn local_receipts_and_remote_handoff() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut db = Connection::open(file.path()).unwrap();
        ledger::ensure_schema(&mut db).unwrap();
        db.execute(
            "INSERT INTO plan_fill_settings VALUES(1,'local','','','')",
            [],
        )
        .unwrap();
        let submit = |db: &mut Connection, id: &str, symbol: &str| {
            let form = json!({"request_id":id,"symbol":symbol,"period":"1d","side":"BUY","last_close":10.123456789,
                "details":{"title":"保留","risk":{"qty":25},"levels":{"previous_low":9,"platform_high":12}}});
            run(file.path(), db, "CN", form.as_object().unwrap().clone())
                .unwrap()
                .unwrap()
        };
        let id = "a".repeat(32);
        let reply = submit(&mut db, &id, "SH.600000").unwrap();
        let data: Value = serde_json::from_str(&reply.json).unwrap();
        assert_eq!(data["fields"]["entry_price"], json!(10.12345679));
        assert!(data["fields"].get("title").is_none());
        assert_eq!(data["fields"]["stop"], 9.0);
        assert_eq!(data["fields"]["take_profit"], 12.0);
        assert!(data["fields"]["exit_note"]
            .as_str()
            .unwrap()
            .contains("T+1"));
        assert_eq!(submit(&mut db, &id, "SH.600000").unwrap().code, 409);
        assert_eq!(
            submit(&mut db, &"b".repeat(32), "US.TEST").unwrap().code,
            422
        );
        db.execute("UPDATE plan_fill_settings SET provider='openclaw'", [])
            .unwrap();
        assert!(submit(&mut db, &"c".repeat(32), "SH.600000").is_none());
        let counts: (i64, i64, i64) = db
            .query_row(
                "SELECT count(*),sum(status='success'),sum(status='failed') FROM plan_fill_runs",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(counts, (2, 1, 1));
        assert_eq!(
            db.query_row("SELECT count(*) FROM ledger_plans", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
