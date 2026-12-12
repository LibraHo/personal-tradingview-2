//! Read versioned OpenD securities directories without calling the quote process.
use crate::chart_http::{response, Body};
use hyper::{Response, StatusCode};
use nas_market_storage::directory::{self, Row};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const CN: &[&str] = &[
    "symbol_directory.SH",
    "symbol_directory.SH.IDX",
    "symbol_directory.SH.ETF",
    "symbol_directory.SZ",
    "symbol_directory.SZ.IDX",
    "symbol_directory.SZ.ETF",
];
const US: &[&str] = &["symbol_directory.US", "symbol_directory.US.ETF"];

#[derive(Default)]
pub struct Directory {
    snapshots: [Mutex<Option<Snapshot>>; 2],
}

struct Snapshot {
    loaded: Instant,
    version: Vec<(String, String)>,
    rows: Arc<Vec<Row>>,
}

#[derive(Serialize)]
struct Matches<'a> {
    results: Vec<directory::Hit<'a>>,
    stale: bool,
    refreshing: bool,
    source: &'static str,
    message: &'static str,
}

fn row(code: String, name: String, kind: String, priority: i64) -> Row {
    let symbol = code.to_lowercase();
    let short = name.replace(' ', "").to_lowercase();
    (code, name, kind, priority, symbol, short)
}

fn snapshot(db: &Connection, us: bool) -> rusqlite::Result<Vec<Row>> {
    let mut query = db.prepare(&directory::snapshot_sql(us))?;
    let mut rows = query
        .query_map([], |item| {
            let kind = item
                .get::<_, Option<String>>(2)?
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "stock".into());
            Ok(row(item.get(0)?, item.get(1)?, kind, 0))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !us {
        let mut query = db.prepare("SELECT kind FROM symbol_kinds WHERE symbol=?")?;
        for (code, name) in directory::ETFS {
            let kind = query
                .query_row([code], |item| item.get::<_, Option<String>>(0))
                .optional()?;
            if kind.is_none() || kind.as_ref().is_some_and(|k| k.as_deref() == Some("etf")) {
                rows.push(row(code.into(), name.into(), "etf".into(), 1));
            }
        }
    }
    Ok(rows)
}

fn whitespace(ch: char) -> bool {
    ch.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&ch)
}

impl Directory {
    pub fn read(
        &self,
        path: &Path,
        socket: &Path,
        feed: Option<&str>,
        args: &str,
    ) -> Option<Response<Body>> {
        let params: HashMap<_, _> = form_urlencoded::parse(args.as_bytes()).collect();
        let get = |key: &str| params.get(key).map(|v| v.as_ref());
        let market = get("market").unwrap_or("CN");
        let query = get("q").unwrap_or("");
        let limit = get("limit").unwrap_or("12").parse::<i64>().ok()?;
        if !matches!(market, "CN" | "US")
            || query.chars().count() > 32
            || !(1..=20).contains(&limit)
        {
            return Some(response(
                StatusCode::BAD_REQUEST,
                "application/json",
                r#"{"detail":"请选择沪深或美股市场，关键词最多 32 字，最多返回 20 项"}"#,
            ));
        }
        let query = query
            .chars()
            .filter(|&c| !whitespace(c))
            .collect::<String>()
            .to_lowercase();
        if query.is_empty() {
            return Some(response(
                StatusCode::OK,
                "application/json",
                r#"{"results":[],"stale":false,"source":"nas_cache"}"#,
            ));
        }
        let routes: serde_json::Value = serde_json::from_str(feed?).ok()?;
        match routes[market]["search_symbols"].as_str()? {
            "opend" => {}
            "disabled" => {
                return Some(response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "application/json",
                    r#"{"detail":"行情源 disabled 未提供证券搜索"}"#,
                ))
            }
            _ => return None,
        }
        let us = market == "US";
        let (rows, stale, refreshing) = self.load(path, socket, us)?;
        let payload = Matches {
            results: directory::search(&rows, &query, limit as usize),
            stale,
            refreshing,
            source: "nas_cache",
            message: directory::message(stale, refreshing),
        };
        Some(response(
            StatusCode::OK,
            "application/json",
            serde_json::to_vec(&payload).ok()?,
        ))
    }

    fn load(&self, path: &Path, socket: &Path, us: bool) -> Option<(Arc<Vec<Row>>, bool, bool)> {
        // Snapshot version, membership and names are read in a single SQLite transaction.
        // Never hold the snapshot mutex while ranking results or formatting the response.
        let mut cache = self.snapshots[us as usize].lock().ok()?;
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        db.busy_timeout(Duration::from_secs(5)).ok()?;
        let tx = db.transaction().ok()?;
        let mut query = tx
            .prepare(
                "SELECT key,value FROM settings WHERE key GLOB 'symbol_directory.*' ORDER BY key",
            )
            .ok()?;
        let versions = query
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .ok()?;
        let mut pending: HashSet<_> = if us { US } else { CN }.iter().copied().collect();
        let cutoff = crate::trade_http::now() - 86400.;
        let mut version = Vec::new();
        for item in versions {
            let (name, stamp) = item.ok()?;
            if name.contains(".US") != us {
                continue;
            }
            if stamp.trim().parse::<f64>().ok()? > cutoff {
                pending.remove(name.as_str());
            }
            version.push((name, stamp));
        }
        let stale = !pending.is_empty();
        let refreshing = stale
            && fs::read_to_string(socket.with_extension("directory"))
                .ok()?
                .lines()
                .any(|key| pending.contains(key));
        if let Some(previous) = cache.as_ref() {
            if previous.version == version && previous.loaded.elapsed() < Duration::from_secs(30) {
                return Some((previous.rows.clone(), stale, refreshing));
            }
        }
        let loaded = Instant::now();
        let rows = Arc::new(snapshot(&tx, us).ok()?);
        *cache = Some(Snapshot {
            version,
            loaded,
            rows: rows.clone(),
        });
        Some((rows, stale, refreshing))
    }
}
