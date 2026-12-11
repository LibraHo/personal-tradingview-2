//! Validate browser and agent journal edits before entering their revision-checked SQLite transactions.
use crate::{http_reply::Reply, review_routes};
use hyper::Method;
use nas_market_storage::{
    ledger,
    review::{self, RuleResult, SaveRule},
    review_write::{self, Entry},
};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub enum Edit {
    Ledger(crate::ledger_edits::Edit),
    Rule(Option<String>),
    Entry {
        day: String,
        week: bool,
        partial: bool,
        agent: bool,
    },
}
impl Edit {
    pub fn needs_body(&self) -> bool {
        match self {
            Self::Ledger(e) => e.needs_body(),
            _ => true,
        }
    }
    pub fn parse(method: &Method, path: &str, agent: bool) -> Option<Self> {
        if let Some(edit) = crate::ledger_edits::Edit::parse(method, path) {
            return Some(Self::Ledger(edit));
        }
        if method == Method::POST && path == "rules" {
            return Some(Self::Rule(None));
        }
        let (kind, key) = path.split_once('/')?;
        if key.is_empty() || key.contains('/') {
            return None;
        }
        match (method, kind) {
            (&Method::PUT, "rules") => Some(Self::Rule(Some(key.into()))),
            (&Method::PUT, "days" | "weeks") | (&Method::PATCH, "days")
                if method != Method::PATCH || agent =>
            {
                Some(Self::Entry {
                    day: key.into(),
                    week: kind == "weeks",
                    partial: method == Method::PATCH,
                    agent,
                })
            }
            _ => None,
        }
    }
}
type Fields = Map<String, Value>;
fn clock() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
fn bounded<'a>(s: &'a Value, min: usize, max: usize) -> Option<&'a str> {
    s.as_str()
        .filter(|s| (min..=max).contains(&s.chars().count()))
}
fn normalized(body: &Fields, week: bool, require_revision: bool, partial: bool) -> Option<Fields> {
    let mut values = if week {
        json!({"revision":0,"focus_rule_id":"","action":"","summary":""})
    } else {
        json!({"revision":0,"traded":true,"violations":[],"symbols":[],"context":"","reason":"","lesson":"","plan":""})
    };
    let out = values.as_object_mut()?;
    if body.keys().any(|k| !out.contains_key(k))
        || require_revision && !body.contains_key("revision")
        || !week && !partial && !body.contains_key("traded")
    {
        return None;
    }
    for (k, v) in body {
        match k.as_str() {
            "revision" => {
                v.as_i64().filter(|n| (0..i64::MAX).contains(n))?;
            }
            "traded" => {
                v.as_bool()?;
            }
            "violations" => {
                v.as_array()
                    .filter(|vs| vs.len() <= 100 && vs.iter().all(Value::is_string))?;
            }
            "symbols" => {
                let mut rows = Vec::new();
                for item in v.as_array().filter(|vs| vs.len() <= 50)? {
                    let raw = item.as_object()?;
                    if raw
                        .keys()
                        .any(|s| !matches!(s.as_str(), "symbol" | "name" | "note"))
                    {
                        return None;
                    }
                    let code = bounded(raw.get("symbol")?, 1, 24)?;
                    let name = match raw.get("name") {
                        Some(s) => bounded(s, 0, 80)?,
                        None => "",
                    };
                    let note = match raw.get("note") {
                        Some(s) => bounded(s, 0, 2000)?,
                        None => "",
                    };
                    rows.push(json!({"symbol":code,"name":name,"note":note}));
                }
                out.insert(k.clone(), Value::Array(rows));
                continue;
            }
            "focus_rule_id" => {
                bounded(v, 0, 64)?;
            }
            _ => {
                bounded(v, 0, 5000)?;
            }
        }
        out.insert(k.clone(), v.clone());
    }
    Some(std::mem::take(out))
}
fn merge_day(old: &str, changes: &Fields) -> Option<String> {
    let old: Value = serde_json::from_str(old).ok()?;
    let mut base = Fields::new();
    if old.is_null() {
        base.insert("traded".into(), Value::Bool(true));
    } else {
        for k in [
            "revision", "traded", "symbols", "context", "reason", "lesson", "plan",
        ] {
            base.insert(k.into(), old.get(k)?.clone());
        }
        let ids = old["violations"]
            .as_array()?
            .iter()
            .map(|v| v.get("id").cloned())
            .collect::<Option<Vec<_>>>()?;
        base.insert("violations".into(), Value::Array(ids));
    }
    base.extend(changes.clone());
    Some(Value::Object(normalized(&base, false, true, false)?).to_string())
}
fn ensure(db: &mut Connection) -> rusqlite::Result<()> {
    review::ensure_schema(db)?;
    ledger::ensure_schema(db)
}
fn outcome(result: RuleResult, day: bool) -> Option<Reply> {
    match result {
        RuleResult::Invalid(code, msg) => Some(Reply::detail(code, msg)),
        RuleResult::Legacy => None,
        RuleResult::Saved(value) => {
            // Never replay a committed write. Validated day text can now be annotated without I/O.
            let data = if day {
                review::annotate(value).expect("validated daily entry")
            } else {
                value
            };
            Some(review_routes::json_reply(&data))
        }
    }
}
impl Edit {
    pub fn run(
        &self,
        path: &Path,
        db: &mut Connection,
        query: &str,
        body: &[u8],
    ) -> Option<rusqlite::Result<Option<Reply>>> {
        let fields = form_urlencoded::parse(query.as_bytes()).collect::<indexmap::IndexMap<_, _>>();
        let market = fields.get("market")?.as_ref();
        if !matches!(market, "US" | "CN") {
            return None;
        }
        if let Self::Ledger(edit) = self {
            return edit.run(path, db, market, body);
        }
        let body: Fields = serde_json::from_slice(body).ok()?;
        match self {
            Self::Ledger(_) => unreachable!(),
            Self::Rule(id) => {
                let title = bounded(body.get("title")?, 1, 120)?.trim_matches(|c: char| {
                    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
                });
                let change = if id.is_some() {
                    if body.len() != 3 {
                        return None;
                    }
                    SaveRule::Update {
                        active: body.get("active")?.as_bool()?,
                        revision: body
                            .get("revision")?
                            .as_i64()
                            .filter(|n| (1..i64::MAX).contains(n))?,
                    }
                } else {
                    if body.len() != 1 {
                        return None;
                    }
                    SaveRule::Add { created: clock() }
                };
                if title.is_empty() {
                    return Some(Ok(Some(Reply::detail(422, "请输入交易纪律"))));
                }
                let id = match id {
                    Some(id) => id.clone(),
                    None => nas_market_trading::uuid_hex().ok()?,
                };
                Some(
                    ensure(db)
                        .and_then(|_| review::save_rule(path, market, &id, title, change))
                        .map(|v| outcome(v, false)),
                )
            }
            Self::Entry {
                day,
                week,
                partial,
                agent,
            } => {
                let data = normalized(&body, *week, *agent, *partial)?;
                if *partial && body.len() == 1 {
                    return Some(Ok(Some(Reply::detail(422, "请提供至少一个复盘字段"))));
                }
                let date = match review_routes::date(day) {
                    Ok(v) => v,
                    Err(reply) => return Some(Ok(Some(reply))),
                };
                let day = if *week {
                    review_routes::monday(date).to_string()
                } else {
                    day.clone()
                };
                let revision = data["revision"].as_i64()?;
                let payload = if *partial {
                    String::new()
                } else {
                    Value::Object(data).to_string()
                };
                let entry = Entry {
                    path,
                    market,
                    day: &day,
                    weekly: *week,
                    revision,
                    body: &payload,
                };
                Some(
                    ensure(db)
                        .and_then(|_| {
                            review_write::write_entry(
                                entry,
                                |s| merge_day(s, &body).ok_or(()),
                                || Ok(clock()),
                            )
                        })
                        .map(|r| r.ok().and_then(|out| outcome(out, !week))),
                )
            }
        }
    }
}
