//! Browser and scoped-API routes for persisted scanner plans and market events.
use crate::{
    http_reply::Reply,
    legacy_json::{json_bytes, stored},
};
use hyper::Method;
use indexmap::IndexMap;
use nas_market_trading::{gateway, scopes};
use rusqlite::{params_from_iter, types::Value, Connection, OptionalExtension};
use serde_json::value::RawValue;
use std::path::Path;

#[derive(serde::Deserialize)]
pub struct Sources {
    #[serde(default)]
    pub watch_sources: crate::watchlists::Sources,
    pub scanner_feed: Option<String>,
    pub scanner_market_menu: Option<String>,
    pub archive_provider: Option<crate::archive_status::Provider>,
}

enum Operation {
    Markets,
    ArchiveStatus,
    ArchiveSync,
    Review(crate::review_routes::Route),
    ReviewEdit(crate::review_edits::Edit),
    PlanEdit(crate::scanner_plans::Edit),
    PushProfiles,
    Plans,
    Watchlists,
    ScopePreview,
    Tokens,
    Issue,
    Revoke(String),
    Plan(String),
    Results(String),
    Delete(String),
    Events,
    Jobs,
    Job(String),
    Receipt(String),
}

pub struct Route {
    operation: Operation,
    scope: Option<&'static str>,
}

impl Route {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let review = path
            .strip_prefix("/api/v1/review/")
            .map(|s| (true, s))
            .or_else(|| path.strip_prefix("/api/review/").map(|s| (false, s)));
        if let Some((agent, raw)) = review {
            let suffix = percent_encoding::percent_decode_str(raw)
                .decode_utf8()
                .ok()?;
            let operation = if method == Method::GET {
                if matches!(suffix.as_ref(), "ledger/broker" | "ledger/opend") {
                    Operation::ArchiveStatus
                } else {
                    Operation::Review(crate::review_routes::Route::parse(&suffix, agent)?)
                }
            } else if method == Method::POST && matches!(suffix.as_ref(), "ledger/broker/sync" | "ledger/opend/sync") {
                Operation::ArchiveSync
            } else {
                Operation::ReviewEdit(crate::review_edits::Edit::parse(method, &suffix, agent)?)
            };
            return Some(Self {
                operation,
                scope: agent.then(|| scopes::required(method.as_str(), path, true)),
            });
        }
        let (api, suffix) = if let Some(p) = path.strip_prefix("/api/v1/") {
            (true, p)
        } else {
            (false, path.strip_prefix("/api/scanner/")?)
        };
        let suffix = percent_encoding::percent_decode_str(suffix)
            .decode_utf8()
            .ok()?;
        let operation = match (method, suffix.as_ref()) {
            (&Method::GET, "markets") if api => Operation::Markets,
            (&Method::GET, "tokens") if api => Operation::Tokens,
            (&Method::POST, "tokens") if api => Operation::Issue,
            (&Method::POST, "scope-preview") => Operation::ScopePreview,
            (&Method::GET, "watchlists") => Operation::Watchlists,
            (&Method::GET, "push-profiles") => Operation::PushProfiles,
            (&Method::GET, "plans") => Operation::Plans,
            (&Method::POST, "plans") => Operation::PlanEdit(crate::scanner_plans::Edit::Create),
            (&Method::POST, p) if p.starts_with("plans/") && p.ends_with("/copy") => {
                let id=p.strip_prefix("plans/")?.strip_suffix("/copy")?;
                if id.is_empty() || id.contains('/') {return None;}
                Operation::PlanEdit(crate::scanner_plans::Edit::Copy(id.to_owned()))
            }
            (&Method::GET, p) if p.starts_with("plans/") && p.ends_with("/results") => {
                let id = p.strip_prefix("plans/")?.strip_suffix("/results")?;
                if id.is_empty() || id.contains('/') { return None; }
                Operation::Results(id.to_owned())
            }
            (&Method::GET, "events") => Operation::Events,
            (&Method::GET, "jobs") => Operation::Jobs,
            (method, p) => {
                let (resource, id) = p.split_once('/')?;
                if id.is_empty() || id.contains('/') {
                    return None;
                }
                match (method, resource) {
                    (&Method::GET, "plans") => Operation::Plan(id.to_owned()),
                    (&Method::PUT, "plans") => Operation::PlanEdit(crate::scanner_plans::Edit::Update(id.to_owned())),
                    (&Method::DELETE, "plans") => Operation::Delete(id.to_owned()),
                    (&Method::GET, "jobs") => Operation::Job(id.to_owned()),
                    (&Method::DELETE, "tokens") if api => Operation::Revoke(id.to_owned()),
                    (&Method::GET, "requests") if api => Operation::Receipt(id.to_owned()),
                    _ => return None,
                }
            }
        };
        let scope =
            api.then(|| scopes::required(method.as_str(), &format!("/api/v1/{suffix}"), false));
        Some(Self { operation, scope })
    }

    pub fn needs_body(&self) -> bool {
        match &self.operation {
            Operation::ReviewEdit(edit) => edit.needs_body(),
            Operation::PlanEdit(edit) => edit.needs_body(),
            op => matches!(op, Operation::Issue | Operation::ScopePreview),
        }
    }

    pub fn archive_sync(&self) -> bool {
        matches!(self.operation, Operation::ArchiveSync)
    }

    fn writes(&self) -> bool {
        matches!(
            self.operation,
            Operation::ArchiveSync | Operation::PlanEdit(_) | Operation::Delete(_) | Operation::Issue | Operation::Revoke(_)
        )
    }

    pub fn handle(
        &self,
        path: &Path,
        credential: Option<&str>,
        query: &str,
        origin: &str,
        configuration: &Sources,
        body: Option<&[u8]>,
    ) -> Option<Result<Reply, rusqlite::Error>> {
        // FastAPI decodes JSON syntax before dependencies. Delegate unusual
        // encodings and schema errors with the original body intact.
        let object = if self.needs_body() {
            let text = stored(Value::Blob(body?.to_vec()), false)?;
            Some(serde_json::from_str::<IndexMap<String, Box<RawValue>>>(&text).ok()?)
        } else {
            None
        };
        let token = credential
            .and_then(|v| v.split_once(' '))
            .filter(|(scheme, token)| scheme.eq_ignore_ascii_case("bearer") && !token.is_empty())
            .map(|(_, token)| token);
        if self.scope.is_some() && token.is_none() {
            return Some(Ok(Reply::detail(401, "需要 Bearer API token")));
        }
        if !path.is_file() {
            return None;
        }
        let result = (|| -> rusqlite::Result<Option<Reply>> {
            let mut db = nas_market_storage::open_wal(path)?;
            // A deletion and its scope check see the same row state.
            let mut initialize_archive = false;
            if matches!(self.operation, Operation::ArchiveStatus | Operation::ArchiveSync) {
                let Some(provider) = &configuration.archive_provider else { return Ok(None) };
                db.busy_timeout(std::time::Duration::from_secs(30))?;
                initialize_archive = provider.needs_init(&db)?;
            }
            let behavior = if self.writes() || initialize_archive {
                rusqlite::TransactionBehavior::Immediate
            } else {
                rusqlite::TransactionBehavior::Deferred
            };
            let tx = db.transaction_with_behavior(behavior)?;
            if let Some(scope) = self.scope {
                match authorize(&tx, token.unwrap_or_default(), scope)? {
                    Some(Ok(())) => {}
                    Some(Err(reply)) => return Ok(Some(reply)),
                    None => return Ok(None),
                }
            }
            let reply = match &self.operation {
                Operation::ArchiveSync => {
                    let Some(provider) = &configuration.archive_provider else { return Ok(None) };
                    provider.enqueue(&tx, query)?
                }
                Operation::ArchiveStatus => {
                    let Some(provider) = &configuration.archive_provider else { return Ok(None) };
                    Some(provider.status(&tx, query)?)
                }
                Operation::Markets => configuration.scanner_market_menu.as_ref().map(|json| Reply {code: 200, json: json.clone()}),
                Operation::ReviewEdit(edit) => {
                    tx.commit()?;
                    return edit
                        .run(path, &mut db, query, body.unwrap_or_default())
                        .unwrap_or(Ok(None));
                }
                Operation::Review(route) => {
                    tx.commit()?;
                    return route.read(path, &mut db, query);
                }
                Operation::ScopePreview => crate::watchlists::preview(
                    &tx,
                    object.as_ref().expect("preview body decoded"),
                    &configuration.watch_sources,
                )?,
                Operation::Tokens => crate::scanner_tokens::list(&tx, false)?,
                Operation::Issue => {
                    crate::scanner_tokens::issue(&tx, object.as_ref().expect("token body decoded"))?
                }
                Operation::Revoke(id) => {
                    tx.execute("UPDATE scan_tokens SET revoked=1 WHERE id=?", [id])?;
                    Some(Reply {
                        code: 200,
                        json: r#"{"ok":true}"#.into(),
                    })
                }
                Operation::PushProfiles => crate::notification_routes::choices(&tx)?,
                Operation::Plans => {
                    let mut stmt =
                        tx.prepare("SELECT payload FROM scan_plans ORDER BY updated DESC")?;
                    let mut items = Vec::new();
                    for cell in stmt.query_map([], |r| r.get(0))? {
                        let Some(item) = stored(cell?, true) else {
                            return Ok(None);
                        };
                        items.push(item);
                    }
                    Some(Reply {
                        code: 200,
                        json: format!(r#"{{"items":[{}]}}"#, items.join(",")),
                    })
                }
                Operation::Results(id) => crate::scanner_results::read(&tx, id, query, configuration.scanner_feed.as_deref())?,
                Operation::Plan(id) => {
                    let row = tx
                        .query_row("SELECT payload FROM scan_plans WHERE id=?", [id], |r| {
                            r.get(0)
                        })
                        .optional()?;
                    match row {
                        None => Some(Reply::detail(404, "记录不存在")),
                        Some(cell) => stored(cell, true).map(|json| Reply { code: 200, json }),
                    }
                }
                Operation::Delete(id) => {
                    tx.execute("DELETE FROM scan_plans WHERE id=?", [id])?;
                    Some(Reply {
                        code: 200,
                        json: r#"{"ok":true,"note":"既有监控保留创建时的方案版本"}"#.into(),
                    })
                }
                Operation::PlanEdit(edit) => edit.apply(&tx, body.unwrap_or_default())?,
                Operation::Watchlists => crate::watchlists::read(&tx, query, &configuration.watch_sources)?,
                Operation::Events => events(&tx, query, origin)?,
                Operation::Jobs => crate::scanner_jobs::list(&tx, query)?,
                Operation::Job(id) => crate::scanner_jobs::get(&tx, id, query, false)?,
                Operation::Receipt(id) => crate::scanner_jobs::get(&tx, id, query, true)?,
            };
            tx.commit()?;
            Ok(reply)
        })();
        // A legacy SQLite decoder can report a more specific read error. Writes
        // are never replayed after a DB or commit failure.
        if result.is_err() && !self.writes() {
            return None;
        }
        result.transpose()
    }
}

pub(crate) fn authorize(
    db: &Connection,
    token: &str,
    required: &str,
) -> rusqlite::Result<Option<Result<(), Reply>>> {
    let cell: Option<Value> = db
        .query_row(
            "SELECT scopes FROM scan_tokens WHERE digest=? AND revoked=0",
            [gateway::owner(token)],
            |r| r.get(0),
        )
        .optional()?;
    let Some(cell) = cell else {
        return Ok(Some(Err(Reply::detail(401, "Token 无效或已撤销"))));
    };
    let Some(encoded) = stored(cell, false) else {
        return Ok(None);
    };
    // Old/custom scope shapes retain their original Python membership semantics in ASGI.
    let Ok(grants) = serde_json::from_str::<Vec<String>>(&encoded) else {
        return Ok(None);
    };
    Ok(Some(if grants.iter().any(|s| s == required) {
        Ok(())
    } else {
        Err(Reply::detail(403, &format!("Token 缺少 {required} 权限")))
    }))
}

fn quote(text: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for &b in text.as_bytes() {
        match b {
            b' ' => result.push('+'),
            b'-' | b'_' | b'.' | b'~' => result.push(b as char),
            b if b.is_ascii_alphanumeric() => result.push(b as char),
            _ => {
                let _ = write!(result, "%{b:02X}");
            }
        }
    }
    result
}

pub(super) fn chart_url(symbol:&str,period:&str, mode:&str,origin:&str)->String {
    let mut link=format!("{origin}/chart?symbol={}&period={}",quote(symbol),quote(period));
    if symbol.starts_with("US.") && period.ends_with('m') && matches!(mode,"all"|"extended") {
        link.push_str("&mode=");
        link.push_str(mode);
    }
    link
}

fn project(cell: Value, cursor: i64, origin: &str) -> Option<String> {
    let raw = json_bytes(cell)?;
    let mut item: IndexMap<String, Box<RawValue>> = serde_json::from_slice(&raw).ok()?;
    item.insert(
        "cursor".into(),
        RawValue::from_string(cursor.to_string()).ok()?,
    );
    let field = |k: &str| match item.get(k) {
        None => Some(String::new()),
        Some(v) if v.get() == "null" => Some(String::new()),
        Some(v) => serde_json::from_str::<String>(v.get()).ok(),
    };
    let symbol = field("symbol")?;
    let period = field("period")?;
    if !symbol.is_empty() && !period.is_empty() {
        let mode = if symbol.starts_with("US.") && period.ends_with('m') {field("session_mode")?} else {String::new()};
        let link = chart_url(&symbol,&period,&mode,origin);
        item.insert(
            "chart_url".into(),
            serde_json::value::to_raw_value(&link).ok()?,
        );
    }
    stored(Value::Text(serde_json::to_string(&item).ok()?), true)
}

fn events(db: &Connection, raw: &str, origin: &str) -> rusqlite::Result<Option<Reply>> {
    let fields: IndexMap<_, _> = form_urlencoded::parse(raw.as_bytes()).collect();
    let param = |k: &str, default: &str| {
        fields
            .get(k)
            .map(|s| s.to_string())
            .unwrap_or_else(|| default.to_owned())
    };
    let parse = |k: &str, d: &str| {
        let v = param(k, d);
        (v.len() <= 19).then(|| v.parse::<i64>().ok()).flatten()
    };
    let Some((after, limit)) = parse("after", "0").zip(parse("limit", "100")) else {
        return Ok(None);
    };
    if after < 0 || !(1..=500).contains(&limit) {
        return Ok(Some(Reply::detail(422, "分页无效")));
    }
    let mut predicates = vec!["cursor>?".to_owned()];
    let mut params = vec![Value::Integer(after)];
    for key in [
        "monitor_id",
        "symbol",
        "market",
        "period",
        "plan_id",
        "confirmation",
    ] {
        let value = param(key, "");
        if value.is_empty() {
            continue;
        }
        if key == "confirmation" && !matches!(value.as_str(), "confirmed" | "preview") {
            return Ok(Some(Reply::detail(422, "确认状态无效")));
        }
        predicates.push(if matches!(key, "monitor_id" | "symbol") {
            format!("{key}=?")
        } else {
            format!("json_extract(payload,'$.{key}')=?")
        });
        params.push(Value::Text(value));
    }
    params.push(Value::Integer(limit + 1));
    let sql = format!(
        "SELECT cursor,payload FROM scan_events WHERE {} ORDER BY cursor LIMIT ?",
        predicates.join(" AND ")
    );
    let mut stmt = db.prepare(&sql)?;
    let mut rows = stmt.query(params_from_iter(params))?;
    let mut items = Vec::new();
    let mut next = after;
    let mut more = false;
    while let Some(row) = rows.next()? {
        if items.len() == limit as usize {
            more = true;
            break;
        }
        next = row.get(0)?;
        let Some(item) = project(row.get(1)?, next, origin) else {
            return Ok(None);
        };
        items.push(item);
    }
    Ok(Some(Reply {
        code: 200,
        json: format!(
            r#"{{"items":[{}],"next_cursor":{next},"has_more":{more}}}"#,
            items.join(",")
        ),
    }))
}
