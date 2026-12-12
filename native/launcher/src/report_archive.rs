//! Browser-owned analysis reports served by both authenticated HTTP listeners.
use crate::{
    chart_http::{response, Body},
    legacy_json::{self, Encoding},
};
use hyper::{
    header::{HeaderValue, CACHE_CONTROL},
    Method, Request, Response, StatusCode,
};
use nas_market_storage::reports;
use serde::Serialize;
use serde_json::value::RawValue;
use std::path::Path;

enum Query {
    Page(i64),
    Job(String),
}
pub struct Read {
    owner: String,
    query: Query,
}

pub(super) fn archive_token(req: &Request<Body>) -> Option<&str> {
    let token = req.headers().get("x-analysis-archive")?.to_str().ok()?;
    if token.len() != 64
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return None;
    }
    Some(token)
}

impl Read {
    pub fn parse(req: &Request<Body>, prefix: &str) -> Option<Self> {
        if req.method() != Method::GET {
            return None;
        }
        let path = req.uri().path().strip_prefix(prefix)?;
        let query = if path.is_empty() {
            let cursor = form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
                .filter(|(k, _)| k == "before")
                .map(|(_, v)| v)
                .last();
            let before = match cursor {
                None => i64::MAX,
                Some(s) if s.bytes().all(|c| c.is_ascii_digit()) => {
                    s.parse::<i64>().ok().filter(|n| *n > 0)?
                }
                _ => return None,
            };
            Query::Page(before)
        } else {
            let id = percent_encoding::percent_decode_str(path.strip_prefix('/')?)
                .decode_utf8()
                .ok()?;
            if id.is_empty() || id.contains('/') {
                return None;
            }
            Query::Job(id.into_owned())
        };
        let token = archive_token(req)?;
        Some(Self {
            owner: nas_market_trading::sha256_hex(token.as_bytes()),
            query,
        })
    }

    pub fn read(self, path: &Path, market: bool) -> Option<Response<Body>> {
        let db = reports::open(path, market).ok()?;
        let json = match self.query {
            Query::Page(before) => {
                #[derive(Serialize)]
                struct Row {
                    seq: i64,
                    id: String,
                    symbol: String,
                    period: String,
                    mode: String,
                    started: String,
                    completed: String,
                }
                #[derive(Serialize)]
                struct Page {
                    reports: Vec<Row>,
                    next: Option<i64>,
                }
                let (rows, next) = reports::page(&db, &self.owner, before).ok()?;
                let reports = rows
                    .into_iter()
                    .map(|row| {
                        let [id, symbol, period, mode, started, completed] = row.fields;
                        Row {
                            seq: row.seq,
                            id,
                            symbol,
                            period,
                            mode,
                            started,
                            completed,
                        }
                    })
                    .collect();
                serde_json::to_string(&Page { reports, next }).ok()?
            }
            Query::Job(id) => {
                let payload = reports::get(&db, &self.owner, &id).ok()?;
                let raw = payload
                    .as_deref()
                    .map(serde_json::from_str::<&RawValue>)
                    .transpose()
                    .ok()?;
                let Some(raw) = raw.filter(|v| v.get() != "null") else {
                    return Some(response(
                        StatusCode::NOT_FOUND,
                        "application/json",
                        r#"{"detail":"没有找到这份归档"}"#,
                    ));
                };
                let mut out = String::new();
                legacy_json::encode(raw, &mut out, 0, Encoding::Compact)?;
                out
            }
        };
        let mut res = response(StatusCode::OK, "application/json", json);
        res.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
        Some(res)
    }
}
