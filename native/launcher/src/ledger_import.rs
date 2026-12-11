//! Normalize manual ledger imports before opening their SQLite transaction.
use crate::{
    http_reply::Reply,
    ledger_edits::{canonical, outcome},
    ledger_routes::symbol,
};
use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use nas_market_storage::{ledger, ledger_archive, ledger_fills};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::path::Path;
type Object = Map<String, Value>;
type ResultReply = Option<rusqlite::Result<Option<Reply>>>;

fn string(data: &mut Object, key: &str, min: usize, max: usize) -> Option<String> {
    let value = data.remove(key)?;
    let s = value.as_str()?.trim();
    (min..=max)
        .contains(&s.chars().count())
        .then(|| s.to_owned())
}
fn optional_text(data: &mut Object, key: &str, min: usize, max: usize) -> Option<Option<String>> {
    if data.get(key).is_none_or(Value::is_null) {
        data.remove(key);
        Some(None)
    } else {
        string(data, key, min, max).map(Some)
    }
}
fn choice(data: &mut Object, key: &str, allowed: &[&str], default: Option<&str>) -> Option<String> {
    let value = match data.remove(key) {
        None => default?.to_owned(),
        Some(v) => v.as_str()?.to_owned(),
    };
    allowed.contains(&value.as_str()).then_some(value)
}
fn number(data: &mut Object, key: &str, positive: bool, nullable: bool) -> Option<Value> {
    match data.remove(key) {
        None | Some(Value::Null) if nullable => Some(Value::Null),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite() && (!positive || *n > 0.))
            .map(|n| json!(n)),
        None => None,
    }
}
fn stamp(data: &mut Object, key: &str) -> Option<String> {
    let raw = data.remove(key)?;
    let raw = raw.as_str()?;
    if !raw.is_ascii() || raw.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let value = DateTime::parse_from_rfc3339(raw).ok()?.with_timezone(&Utc);
    if !(1..=9999).contains(&value.year()) || value.nanosecond() >= 1_000_000_000 {
        return None;
    }
    Some(value.to_rfc3339_opts(chrono::SecondsFormat::Micros, false))
}
fn instrument(data: &mut Object) -> Option<Value> {
    let expiry = match data.remove("expiry") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let text = v.as_str()?;
            let d = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
            if !(1..=9999).contains(&d.year()) || d.to_string() != text {
                return None;
            }
            Some(text.to_owned())
        }
    };
    let right = match data.remove("right") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_str().filter(|s| matches!(*s, "C" | "P"))?.to_owned()),
    };
    let code = string(data, "code", 1, 128)?;
    // The old option parser accepts Unicode decimal digits in two subexpressions.
    if !code.is_ascii() {
        return None;
    }
    Some(
        json!({"symbol":string(data,"symbol",1,128)?,"code":code,"kind":choice(data,"kind",&["stock","option"],None)?,
      "expiry":expiry,"right":right,"strike":number(data,"strike",true,true)?}),
    )
}
fn valid_option(row: &Value) -> bool {
    let code = row["code"].as_str().unwrap();
    let Some((prefix, strike)) = code.rsplit_once(['P', 'C']) else {
        return false;
    };
    if !(1..=10).contains(&strike.len())
        || !strike.bytes().all(|b| b.is_ascii_digit())
        || prefix.len() < 6
    {
        return false;
    }
    let (root, expiry) = prefix.split_at(prefix.len() - 6);
    let symbol = row["symbol"].as_str().unwrap();
    let Some(adjustment) = root.strip_prefix(symbol) else {
        return false;
    };
    let date = row["expiry"].as_str().unwrap();
    adjustment.bytes().all(|b| b.is_ascii_digit())
        && expiry == format!("{}{}{}", &date[2..4], &date[5..7], &date[8..])
        && row["right"].as_str() == code.get(prefix.len()..prefix.len() + 1)
        && strike
            .parse::<u64>()
            .ok()
            .is_some_and(|v| Some(v as f64 / 1000.) == row["strike"].as_f64())
}
fn instrument_error(row: &Value, market: &str) -> Option<&'static str> {
    let underlying = row["symbol"].as_str().unwrap();
    let code = row["code"].as_str().unwrap();
    if !symbol(underlying, market) {
        return Some("请填写当前市场的标的代码");
    }
    let attrs = [&row["expiry"], &row["strike"], &row["right"]];
    if row["kind"] == "stock" {
        return (code != underlying || attrs.iter().any(|v| !v.is_null()))
            .then_some("正股代码须与标的相同，且不能带期权字段");
    }
    if code == underlying || attrs.iter().any(|v| v.is_null()) {
        return Some("期权须提供独立合约代码、到期日、行权价和认购/认沽");
    }
    if market == "US" {
        return (!valid_option(row)).then_some("期权合约代码与标的、到期日、行权价或方向不一致");
    }
    let valid = code.split_once('.').is_some_and(|(venue, id)| {
        matches!(venue, "SH" | "SZ") && id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit())
    });
    (!valid).then_some("A 股期权代码格式应为 SH. 或 SZ. 加八位合约代码")
}
fn integral_options(row: &Value) -> bool {
    row["kind"] != "option" || row["qty"].as_f64().is_some_and(|n| n.fract() == 0.)
}
pub fn manual(path: &Path, db: &mut Connection, market: &str, mut data: Object) -> ResultReply {
    let mut fields = instrument(&mut data)?;
    fields["side"] = json!(choice(
        &mut data,
        "side",
        &["BUY", "SELL", "SELL_SHORT", "BUY_BACK"],
        None
    )?);
    fields["at"] = json!(stamp(&mut data, "at")?);
    fields["qty"] = number(&mut data, "qty", true, false)?;
    fields["price"] = number(&mut data, "price", true, false)?;
    let account = string(&mut data, "account", 1, 128)?;
    let broker = optional_text(&mut data, "broker_id", 1, 128)?;
    let plan = optional_text(&mut data, "plan_id", 0, 32)?;
    let source = choice(
        &mut data,
        "source",
        &["manual", "screenshot"],
        Some("manual"),
    )?;
    let request = string(&mut data, "request_id", 1, 128)?;
    let confirm = data
        .remove("manual_confirm")
        .unwrap_or(Value::Bool(false))
        .as_bool()?;
    if !data.is_empty() || !integral_options(&fields) {
        return None;
    }
    if let Some(msg) = instrument_error(&fields, market) {
        return Some(Ok(Some(Reply::detail(422, msg))));
    }
    if market == "US" && !confirm {
        return Some(Ok(Some(Reply::detail(
            422,
            "美股成交由券商同步，明确补录时请传 manual_confirm=true",
        ))));
    }
    let value = canonical(&fields).ok()?;
    fields["account"] = json!(account);
    fields["broker_id"] = json!(broker);
    fields["plan_id"] = json!(plan);
    fields["source"] = json!(source);
    let fingerprint = nas_market_trading::sha256_hex(canonical(&fields).ok()?.as_bytes());
    let change = ledger_fills::Change::Manual {
        fields: &value,
        account: &account,
        broker: broker.as_deref(),
        plan: plan.as_deref(),
        source: &source,
        request: &request,
        fingerprint: &fingerprint,
    };
    Some(
        ledger::ensure_schema(db)
            .and_then(|_| {
                ledger_fills::change(
                    path,
                    market,
                    change,
                    || nas_market_trading::uuid_hex().map_err(|_| ()),
                    canonical,
                )
            })
            .map(|v| v.ok().and_then(outcome)),
    )
}
pub fn positions(path: &Path, db: &mut Connection, market: &str, mut data: Object) -> ResultReply {
    let at = stamp(&mut data, "as_of")?;
    let complete = data.remove("complete")?.as_bool()?;
    let account = string(&mut data, "account", 1, 128)?;
    let source = choice(
        &mut data,
        "source",
        &["manual", "screenshot"],
        Some("screenshot"),
    )?;
    let raw = data.remove("rows")?;
    let raw = raw.as_array().filter(|a| a.len() <= 5000)?;
    if !data.is_empty() {
        return None;
    }
    let mut rows = Object::new();
    let mut issue = None;
    for raw in raw {
        let mut data = raw.as_object()?.clone();
        let mut row = instrument(&mut data)?;
        row["qty"] = number(&mut data, "qty", false, false)?;
        row["cost"] = number(&mut data, "cost", false, true)?;
        if !integral_options(&row) || !data.is_empty() {
            return None;
        }
        let code = row["code"].as_str()?.to_owned();
        issue = issue
            .or_else(|| instrument_error(&row, market))
            .or_else(|| {
                rows.contains_key(&code)
                    .then_some("同一份持仓截图中合约代码重复")
            });
        row["as_of"] = json!(at);
        row["account"] = json!(account);
        row["source"] = json!(source);
        rows.insert(code, row);
    }
    if let Some(msg) = issue {
        return Some(Ok(Some(Reply::detail(422, msg))));
    }
    let entries = rows
        .iter()
        .map(|(k, row)| {
            Some((
                k.clone(),
                row["symbol"].as_str()?.to_owned(),
                canonical(row).ok()?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    let fingerprint = nas_market_trading::sha256_hex(
        canonical(&json!([at, complete, source, rows]))
            .ok()?
            .as_bytes(),
    );
    let snapshot = ledger_archive::Snapshot {
        market,
        account: &account,
        at: &at,
        complete,
        source: &source,
        rows: &entries,
        fingerprint: Some(&fingerprint),
    };
    Some(
        ledger::ensure_schema(db)
            .and_then(|_| {
                let timeout = db.query_row("PRAGMA busy_timeout", [], |row| row.get(0))?;
                ledger_archive::save(
                    path,
                    snapshot,
                    timeout,
                    std::iter::empty::<
                        Result<ledger_archive::Execution<fn() -> Result<String, ()>>, ()>,
                    >(),
                    || nas_market_trading::uuid_hex().map_err(|_| ()),
                    canonical,
                )
            })
            .map(|v| v.ok().and_then(outcome)),
    )
}
