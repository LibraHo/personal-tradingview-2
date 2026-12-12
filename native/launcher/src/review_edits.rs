//! Validate browser and agent journal edits before entering their revision-checked SQLite transactions.
use crate::{http_reply::Reply, review_routes};
use hyper::Method;
use nas_market_storage::{
    ledger,
    review::{self, RuleResult, SaveRule},
    review_write::{self, Entry},
};
use rusqlite::Connection;
use serde_json::{Map, Value};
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
    crate::review_form::merged(base)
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
        let body = match crate::review_form::input(self, &fields, body)? {
            Ok(body) => body,
            Err(reply) => return Some(Ok(Some(reply))),
        };
        let market = fields.get("market")?.as_ref();
        if let Self::Ledger(edit) = self {
            return edit.run(path, db, market, body);
        }
        match self {
            Self::Ledger(_) => unreachable!(),
            Self::Rule(id) => {
                let title = body.get("title")?.as_str()?.trim_matches(|c: char| {
                    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
                });
                let change = if id.is_some() {
                    SaveRule::Update {
                        active: body.get("active")?.as_bool()?,
                        revision: body
                            .get("revision")?
                            .as_i64()
                            .filter(|n| (1..i64::MAX).contains(n))?,
                    }
                } else {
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
                day, week, partial, ..
            } => {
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
                let revision = body["revision"].as_i64()?;
                let payload = if *partial {
                    String::new()
                } else {
                    serde_json::to_string(&body).ok()?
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
