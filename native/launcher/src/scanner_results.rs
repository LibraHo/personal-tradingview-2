//! Latest matching results include the current watchlist membership and feed in
//! the identity. A monitor with a frozen scope can instead match its plan revision.
use crate::{
    http_reply::Reply,
    legacy_json::{encode, json_bytes, stored, Encoding},
};
use indexmap::IndexMap;
use rusqlite::{params, types::Value as Cell, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::value::{to_raw_value, RawValue};
use std::collections::BTreeSet;

type Object = IndexMap<String, Box<RawValue>>;

fn field<T: DeserializeOwned>(obj: &Object, key: &str) -> Option<T> {
    serde_json::from_str(obj.get(key)?.get()).ok()
}
fn default(raw: &'static str) -> Box<RawValue> {
    RawValue::from_string(raw.to_owned()).expect("valid literal")
}
fn get_or(obj: &Object, key: &str, fallback: &'static str) -> Box<RawValue> {
    obj.get(key).cloned().unwrap_or_else(|| default(fallback))
}
fn set(obj: &mut Object, key: &str, value: impl Serialize) -> Option<()> {
    obj.insert(key.into(), to_raw_value(&value).ok()?);
    Some(())
}
fn json(obj: &Object) -> Option<Reply> {
    let raw = serde_json::to_string(obj).ok()?;
    Some(Reply {
        code: 200,
        json: stored(Cell::Text(raw), true)?,
    })
}
fn normalized_scope(mut scope: Object, workspace: Object) -> Option<(Object, Box<RawValue>)> {
    for name in ["groups", "symbols"] {
        if scope.contains_key(name) {
            let sorted: BTreeSet<String> = field(&scope, name)?;
            set(&mut scope, name, sorted)?;
        }
    }
    scope.shift_remove("selection");
    let kind: String = serde_json::from_str(get_or(&scope, "kind", r#""all""#).get()).ok()?;
    let mut symbols = BTreeSet::<String>::new();
    if !matches!(kind.as_str(), "all" | "groups" | "favorites") {
        return Some((scope, default("null")));
    }
    let market: Option<String> =
        serde_json::from_str(get_or(&scope, "market", "null").get()).ok()?;
    let chosen: BTreeSet<String> =
        serde_json::from_str(get_or(&scope, "groups", "[]").get()).ok()?;
    for group in crate::watchlists::groups(workspace, market.as_deref().filter(|m| !m.is_empty()))?
    {
        let id: String = field(&group, "id")?;
        if kind == "groups" && !chosen.contains(&id) {
            continue;
        }
        if kind == "favorites"
            && id != format!("{}:radar-favorites", field::<String>(&group, "market")?)
        {
            continue;
        }
        let members: Vec<String> =
            serde_json::from_str(get_or(&group, "symbols", "[]").get()).ok()?;
        symbols.extend(members);
    }
    Some((scope, to_raw_value(&symbols).ok()?))
}

fn fingerprint(
    plan: &Object,
    scope: Object,
    workspace: Object,
    feed: &str,
) -> Option<(String, i64)> {
    let (scope, revision) = normalized_scope(scope, workspace)?;
    let periods: BTreeSet<String> = field(plan, "periods")?;
    let mut intraday = periods.iter().any(|p| p.ends_with('m'));
    let mut raw_prices = false;
    let mut structure = false;
    let mut rules: Vec<Object> = field(plan, "rules")?;
    for rule in &mut rules {
        rule.shift_remove("name");
        for (key, val) in [
            ("offset", "0"),
            ("temporal", r#""current""#),
            ("window", "1"),
            ("min_count", "1"),
            ("max_count", "null"),
            ("period", "null"),
        ] {
            rule.entry(key.to_owned()).or_insert_with(|| default(val));
        }
        let period: Option<String> = field(rule, "period")?;
        intraday |= period.is_some_and(|p| p.ends_with('m'));
        for side in ["left", "right"] {
            let mut operand: Object = field(rule, side)?;
            for (key, val) in [
                ("line", r#""""#),
                ("params", "{}"),
                ("value", "6"),
                ("scale", "1"),
                ("offset", "0"),
            ] {
                operand
                    .entry(key.to_owned())
                    .or_insert_with(|| default(val));
            }
            let name: String = field(&operand, "name")?;
            raw_prices |= matches!(name.as_str(), "CHIEF_RESONANCE" | "CHIEF_RESONANCE_PANE");
            if name == "MACD" {
                let line: String = field(&operand, "line")?;
                structure |= matches!(
                    line.as_str(),
                    "顶部钝化"
                        | "底部钝化"
                        | "顶部结构"
                        | "底部结构"
                        | "顶部钝化消失"
                        | "底部钝化消失"
                );
            }
            set(rule, side, operand)?;
        }
    }
    let timing = 9 + i64::from(intraday) + 2 * i64::from(raw_prices) + 4 * i64::from(structure);
    let mut data = Object::new();
    set(&mut data, "market_feed", feed)?;
    set(&mut data, "rules", rules)?;
    set(&mut data, "scope", scope)?;
    data.insert("scope_version".into(), revision);
    set(&mut data, "periods", periods)?;
    for (key, val) in [("join", r#""all""#), ("lookback", "1"), ("live", "true")] {
        data.insert(key.into(), get_or(plan, key, val));
    }
    set(&mut data, "timing_version", timing)?;
    let mut canonical = String::new();
    encode(
        &to_raw_value(&data).ok()?,
        &mut canonical,
        0,
        Encoding::Fingerprint,
    )?;
    Some((nas_market_trading::sha256_hex(canonical.as_bytes()), timing))
}

fn response(plan_id: &str, version: &RawValue, job: Option<Object>, max_age: i64) -> Option<Reply> {
    let Some(mut out) = job else {
        let mut out = Object::new();
        set(&mut out, "status", "not_started")?;
        set(&mut out, "ready", false)?;
        set(&mut out, "fresh", false)?;
        out.insert("job_id".into(), default("null"));
        set(&mut out, "plan_id", plan_id)?;
        out.insert("plan_version".into(), version.to_owned());
        out.insert("retry_after_seconds".into(), default("null"));
        return json(&out);
    };
    let status: String = field(&out, "status")?;
    let finished: Option<f64> =
        serde_json::from_str(get_or(&out, "finished", "null").get()).ok()?;
    let age = finished
        .filter(|f| *f != 0.)
        .map(|f| (crate::trade_http::now() - f).max(0.));
    if age.is_some_and(|a| !a.is_finite() || a > 9e15) {
        return None;
    }
    let fresh = if status == "completed" {
        let reuse: f64 = serde_json::from_str(get_or(&out, "reuse_before", "0").get()).ok()?;
        age.is_some_and(|a| a <= max_age as f64) && reuse > crate::trade_http::now()
    } else {
        false
    };
    let complete = if status == "completed" {
        let excluded: Vec<Box<RawValue>> =
            serde_json::from_str(get_or(&out, "excluded_markets", "[]").get()).ok()?;
        excluded.is_empty() && field::<i64>(&out, "done")? == field::<i64>(&out, "total")?
    } else {
        false
    };
    let rows: Vec<Box<RawValue>> =
        serde_json::from_str(get_or(&out, "results", "[]").get()).ok()?;
    let mut matched = Vec::new();
    for row in rows {
        let item: Object = serde_json::from_str(row.get()).ok()?;
        if field::<String>(&item, "status").as_deref() == Some("matched") {
            matched.push(row);
        }
    }
    set(&mut out, "fresh", fresh)?;
    set(
        &mut out,
        "age_seconds",
        age.map(|s| s.round_ties_even() as i64),
    )?;
    set(&mut out, "results", matched)?;
    set(&mut out, "result_complete", complete)?;
    set(&mut out, "requested_plan_id", plan_id)?;
    out.insert("requested_plan_version".into(), version.to_owned());
    json(&out)
}

pub(super) fn read(
    db: &Connection,
    id: &str,
    query: &str,
    feed: Option<&str>,
) -> rusqlite::Result<Option<Reply>> {
    let Some(feed) = feed else { return Ok(None) };
    let age = form_urlencoded::parse(query.as_bytes())
        .filter(|(k, _)| k == "max_age_seconds")
        .map(|(_, v)| v.into_owned())
        .last()
        .unwrap_or_else(|| "86400".into());
    let Some(age) = age.parse::<i64>().ok().filter(|n| (0..=604800).contains(n)) else {
        return Ok(None);
    };
    let plan: Option<Cell> = db
        .query_row("SELECT payload FROM scan_plans WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(cell) = plan else {
        return Ok(Some(Reply::detail(404, "记录不存在")));
    };
    let decode = |cell| -> Option<Object> { serde_json::from_slice(&json_bytes(cell)?).ok() };
    let Some(plan) = decode(cell) else {
        return Ok(None);
    };
    let Some(plan_id) = field::<String>(&plan, "id") else {
        return Ok(None);
    };
    let version = get_or(&plan, "version", "null");
    let Ok(number) = serde_json::from_str::<Option<i64>>(version.get()) else {
        return Ok(None);
    };
    let Ok(scope) =
        serde_json::from_str::<Object>(get_or(&plan, "scope", r#"{"kind":"all"}"#).get())
    else {
        return Ok(None);
    };
    let mut workspace = Object::new();
    let Ok(kind) = serde_json::from_str::<String>(get_or(&scope, "kind", r#""all""#).get()) else {
        return Ok(None);
    };
    if matches!(kind.as_str(), "all" | "groups" | "favorites") {
        let data: Option<Cell> = db
            .query_row(
                "SELECT value FROM settings WHERE key='workspace'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(cell) = data {
            let Some(value) = decode(cell) else {
                return Ok(None);
            };
            workspace = value;
        }
    }
    let Some((hash, timing)) = fingerprint(&plan, scope, workspace, feed) else {
        return Ok(None);
    };
    let job:Option<String>=db.query_row(
        "SELECT id FROM scan_jobs WHERE json_extract(payload,'$.fingerprint')=? OR (
        json_extract(payload,'$.plan.id')=? AND json_extract(payload,'$.plan.version')=? AND
        json_extract(payload,'$.monitor_snapshot.follow_watchlists')=0 AND
        coalesce(json_extract(payload,'$.market_feed'),'')=? AND coalesce(json_extract(payload,'$.timing_version'),1)=?)
        ORDER BY json_extract(payload,'$.created') DESC LIMIT 1",
        params![hash,plan_id,number,feed,timing],|r|r.get(0)).optional()?;
    let job = if let Some(id) = job {
        let Some(checkpoint) = nas_market_storage::jobs::read_checkpoint(db, &id)? else {
            return Ok(None);
        };
        let Some(view) = crate::scanner_jobs::checkpoint_view(db, checkpoint)? else {
            return Ok(None);
        };
        Some(view)
    } else {
        None
    };
    Ok(response(&plan_id, &version, job, age))
}
