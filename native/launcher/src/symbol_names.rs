//! Cached security names on the public chart listener.
use crate::{
    chart_http::{response, Body},
    watchlists::Sources,
};
use hyper::{Response, StatusCode};
use indexmap::{IndexMap, IndexSet};
use rusqlite::{params_from_iter, Connection, OpenFlags};
use serde::Serialize;
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Default)]
struct Names {
    names: IndexMap<String, Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<Vec<String>>,
}

fn cached(path: &Path, codes: &[String]) -> Option<IndexMap<String, (Option<String>, f64)>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(Duration::from_secs(5)).ok()?;
    let params = vec!["?"; codes.len()].join(",");
    // Preserve the ordering of the rows produced by the original cache query.
    let mut query = db
        .prepare(&format!(
            "SELECT * FROM symbol_names WHERE symbol IN ({params})"
        ))
        .ok()?;
    let rows = query
        .query_map(params_from_iter(codes), |row| {
            Ok((row.get("symbol")?, (row.get("name")?, row.get("updated")?)))
        })
        .ok()?;
    rows.collect::<rusqlite::Result<_>>().ok()
}

pub fn read(path: &Path, sources: &Sources, query: &str) -> Option<Response<Body>> {
    let mut symbols = None;
    let mut prefer = None;
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        match name.as_ref() {
            "symbols" => symbols = Some(value),
            "prefer_cache" => prefer = Some(value),
            _ => {}
        }
    }
    let flag = crate::http_reply::boolean(prefer.as_deref().unwrap_or("false"));
    let (Some(symbols), Some(prefer_cache)) = (symbols.as_deref(), flag) else {
        #[derive(Serialize)]
        struct Error<'a> {
            r#type: &'static str,
            loc: [&'static str; 2],
            msg: &'static str,
            input: Option<&'a str>,
        }
        #[derive(Serialize)]
        struct Invalid<'a> {
            detail: Vec<Error<'a>>,
        }
        let mut detail = Vec::new();
        if symbols.is_none() {
            detail.push(Error {
                r#type: "missing",
                loc: ["query", "symbols"],
                msg: "Field required",
                input: None,
            });
        }
        if flag.is_none() {
            detail.push(Error {
                r#type: "bool_parsing",
                loc: ["query", "prefer_cache"],
                msg: "Input should be a valid boolean, unable to interpret input",
                input: prefer.as_deref(),
            });
        }
        return Some(response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "application/json",
            serde_json::to_vec(&Invalid { detail }).ok()?,
        ));
    };
    // Leave the installed Python Unicode version's uppercase mapping to the compatibility route.
    if !symbols.is_ascii() {
        return None;
    }
    let codes: IndexSet<String> = symbols
        .split(',')
        .map(|s| {
            s.trim_matches(|c: char| {
                c.is_ascii_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c) || c == '\u{b}'
            })
        })
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    if codes.is_empty()
        || codes.len() > 100
        || codes
            .iter()
            .any(|s| !nas_market_storage::scan_scope::radar_symbol(s, true))
    {
        return Some(response(
            StatusCode::BAD_REQUEST,
            "application/json",
            r#"{"detail":"股票代码无效，单次最多一百只"}"#,
        ));
    }
    let mut groups: IndexMap<&str, Vec<String>> = IndexMap::new();
    for code in codes {
        let market = if code.starts_with("US.") { "US" } else { "CN" };
        let provider = sources.get(market)?[1].as_deref()?;
        if !matches!(provider, "disabled" | "opend") {
            return None;
        }
        groups.entry(provider).or_default().push(code);
    }
    let mut result = Names::default();
    let mut missing = Vec::new();
    for (provider, codes) in groups {
        if provider == "disabled" {
            missing.extend(codes);
            continue;
        }
        let rows = cached(path, &codes)?;
        let cutoff = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_secs_f64()
            - 86400.;
        for code in codes {
            if rows.get(&code).is_none_or(|(_, updated)| *updated < cutoff) {
                if !prefer_cache {
                    return None;
                }
                missing.push(code);
            }
        }
        result
            .names
            .extend(rows.into_iter().map(|(code, (name, _))| (code, name)));
    }
    if prefer_cache || !missing.is_empty() {
        result.missing = Some(missing);
    }
    Some(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(&result).ok()?,
    ))
}
