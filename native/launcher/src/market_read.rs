//! Browser and scoped market reads. Provider handles and calendar caches belong
//! to the long-lived worker, while the public query and response belong here.
use crate::http_reply::boolean;
use hyper::Method;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

pub struct Query {
    pub request: Vec<u8>,
    shape: Shape,
    pub cache: Option<crate::radar_cache::Request>,
    pub private_no_store: bool,
}
enum Shape {
    Direct,
    Health,
    Bars,
    Filter(String),
}

impl Query {
    pub fn parse(method: &Method, path: &str, args: &str) -> Option<Self> {
        let name = path.strip_prefix("/api/")?;
        let expected = match name {
            "quote/retry" | "watchlists/import" | "watchlists/import-moomoo" => Method::POST,
            _ => Method::GET,
        };
        if name == "scanner/inbox" {
            if !matches!(*method, Method::GET | Method::POST) {
                return None;
            }
        } else if method != expected {
            return None;
        }
        let params: HashMap<_, _> = form_urlencoded::parse(args.as_bytes()).collect();
        let get = |key: &str| params.get(key).map(|v| v.as_ref());
        let number = |key: &str| -> Option<Option<f64>> {
            let Some(raw) = get(key) else {
                return Some(None);
            };
            let n = raw.parse::<f64>().ok()?;
            n.is_finite().then_some(Some(n))
        };
        let integer = |key: &str, default: i64| -> Option<i64> {
            get(key)
                .map(str::parse)
                .transpose()
                .ok()
                .map(|v| v.unwrap_or(default))
        };
        let optional_days = || get("days").map(str::parse::<i64>).transpose().ok();
        let adjustment = || match get("adjustment") {
            None => Some(None),
            Some("none") => Some(Some("none")),
            _ => None,
        };
        let market = get("market").unwrap_or("CN");
        let kind = get("kind").unwrap_or("industry");
        let page = get("page").unwrap_or("");
        let symbol = get("symbol");
        let mut shape = Shape::Direct;
        let command = match name {
            "v1/chan" if crate::canonical_reads::enabled() =>
                crate::canonical_reads::structure(args, true)?,
            "radar/liquidity" if crate::canonical_reads::enabled() => {
                let p = crate::canonical_reads::params(args, &["market"])?;
                let market = p.get("market").copied().unwrap_or("CN");
                if !matches!(market, "CN" | "US") { return None; }
                json!(["radar", ["heatmap", market, "liquidity", ""]])
            }
            // The browser inbox is query-only, including POST. Keep the installed
            // ASGI validator for noncanonical or invalid input before dispatch.
            "scanner/inbox" if method == Method::GET => json!(["inbox", [0, 0]]),
            "scanner/inbox" => {
                let raw = get("cursor")?;
                if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let cursor = raw.parse::<i64>().ok()?;
                let clear = match get("field")? {
                    "read" => 0,
                    "clear" => cursor,
                    _ => return None,
                };
                if cursor == 0 || !nas_market_storage::jobs::valid_inbox_request(cursor, clear) {
                    return None;
                }
                json!(["inbox", [cursor, clear]])
            }
            "scanner/health" | "v1/health" => {
                shape = Shape::Health;
                json!(["health", []])
            }
            "status" => json!(["status", [get("market").unwrap_or("US")]]),
            "watchlists/import" | "watchlists/import-moomoo" => {
                json!(["import_watchlists", [get("market")]])
            }
            "quote/retry" => json!(["retry_quote", [symbol?]]),
            "symbols/names" => json!(["symbol_names", [
                get("symbols")?, boolean(get("prefer_cache").unwrap_or("false"))?
            ]]),
            "quotes" | "v1/quotes" => json!(["quotes", [get("symbols")?]]),
            "depth" => json!(["depth", [symbol?]]),
            "order-flow" => json!(["order_flow", [symbol?]]),
            "capital-flow" => json!([
                "capital_flow",
                [symbol?, get("cycle").unwrap_or("intraday")]
            ]),
            "classified-vwap" => json!([
                "classified_vwap",
                [
                    symbol?,
                    number("small")?,
                    number("medium")?,
                    number("large")?,
                    get("direction").unwrap_or("all")
                ]
            ]),
            "option-profile" if boolean(get("chain").unwrap_or("false"))? => json!([
                "option_volume_profile", [symbol?, get("expiry").unwrap_or(""), true]
            ]),
            "option-profile" => json!([
                "option_volume_profile",
                [symbol?, get("expiry").unwrap_or("")]
            ]),
            "symbols/search" => json!([
                "search_symbols",
                [get("q").unwrap_or(""), market, integer("limit", 12)?]
            ]),
            "chips/summary" => json!([
                "chip_summary",
                [get("market")?, integer("offset", 0)?, integer("limit", 20)?]
            ]),
            "bars" => json!([
                "bars_response",
                [
                    symbol?,
                    get("period").unwrap_or("5m"),
                    get("mode").unwrap_or("all"),
                    optional_days()?,
                    integer("limit", 5000)?,
                    boolean(get("refresh").unwrap_or("false"))?,
                    boolean(get("prefer_cache").unwrap_or("false"))?,
                    adjustment()?
                ]
            ]),
            "bars/window" => json!([
                "bars_window",
                [
                    symbol?,
                    get("period")?,
                    get("mode")?,
                    get("start")?.parse::<i64>().ok()?,
                    get("end")?.parse::<i64>().ok()?,
                    adjustment()?
                ]
            ]),
            "bars/older" => json!([
                "older_bars",
                [
                    symbol?,
                    get("period")?,
                    get("mode")?,
                    get("before")?.parse::<i64>().ok()?,
                    integer("limit", 1000)?,
                    adjustment()?
                ]
            ]),
            "indicators" => json!([
                "indicators",
                [
                    symbol?,
                    get("period")?,
                    get("mode")?,
                    get("name")?,
                    get("params").unwrap_or("{}"),
                    get("reset").unwrap_or("session"),
                    optional_days()?
                ]
            ]),
            "opening-range" => json!(["opening_range", [symbol?, get("date")]]),
            "chart/time-grid" => {
                let day = get("day")?;
                let anchor = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
                if anchor.to_string() != day
                    || !(1..=9999).contains(&chrono::Datelike::year(&anchor))
                {
                    return None;
                }
                json!([
                    "time_grid",
                    [
                        symbol?,
                        get("period")?,
                        get("mode")?,
                        day,
                        get("label").unwrap_or("start")
                    ]
                ])
            }
            "v1/bars" => {
                let code = symbol?;
                let market = if code.to_uppercase().starts_with("US.") {
                    "US"
                } else {
                    "CN"
                };
                shape = Shape::Bars;
                json!(["bars", [code, get("period").unwrap_or("1d"), market]])
            }
            "radar/limit-up" | "v1/limit-up" => json!(["limit_board", [get("day")]]),
            "radar/analytics" | "v1/emotion/analytics" => json!([
                "analytics",
                [market, boolean(get("refresh").unwrap_or("false"))?]
            ]),
            "v1/sectors" | "v1/sectors/heatmap" | "v1/sectors/members" | "v1/emotion"
            | "radar/catalog" | "radar/heatmap" | "radar/members" | "radar/emotion" => {
                let api = name.starts_with("v1/");
                let target = if api { "sector" } else { "radar" };
                if name == "v1/sectors" {
                    if let Some(q) = get("q").filter(|q| !q.is_empty()) {
                        shape = Shape::Filter(q.to_lowercase())
                    }
                }
                match name {
                    "v1/sectors/members" | "radar/members" => json!([target, ["members", symbol?]]),
                    "v1/emotion" | "radar/emotion" => {
                        json!([target, ["emotion", market, symbol.unwrap_or("")]])
                    }
                    "v1/sectors" if kind != "theme" => json!([target, ["catalog", market, kind]]),
                    "radar/catalog" => json!([target, ["catalog", market, kind]]),
                    _ => json!([target, ["heatmap", market, kind, page]]),
                }
            }
            _ => return None,
        };
        Some(Self {
            request: serde_json::to_vec(&command).ok()?,
            cache: crate::radar_cache::Request::parse(&command),
            shape,
            private_no_store: name == "v1/chan",
        })
    }

    pub async fn project(&self, db: &Path, raw: Vec<u8>) -> Option<Vec<u8>> {
        match &self.shape {
            Shape::Direct => Some(raw),
            Shape::Health => {
                let db = db.to_owned();
                tokio::task::spawn_blocking(move || health(&db, &raw))
                    .await
                    .ok()?
            }
            Shape::Bars => tokio::task::spawn_blocking(move || bars(&raw)).await.ok()?,
            Shape::Filter(q) => {
                let q = q.clone();
                tokio::task::spawn_blocking(move || filter(&raw, &q))
                    .await
                    .ok()?
            }
        }
    }
}

fn filter(raw: &[u8], q: &str) -> Option<Vec<u8>> {
    let mut data: IndexMap<String, Box<RawValue>> = serde_json::from_slice(raw).ok()?;
    let rows: Vec<&RawValue> = serde_json::from_str(data.get("rows")?.get()).ok()?;
    #[derive(Deserialize)]
    struct Board {
        name: String,
        symbol: String,
    }
    let mut selected = Vec::new();
    for row in rows {
        let Board { name, symbol } = serde_json::from_str(row.get()).ok()?;
        if format!("{name} {symbol}").to_lowercase().contains(q) {
            selected.push(row)
        }
    }
    let replacement = serde_json::value::to_raw_value(&selected).ok()?;
    data.insert("rows".into(), replacement);
    serde_json::to_vec(&data).ok()
}

fn bars(raw: &[u8]) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Bar {
        provider: Option<String>,
        adjustment: Option<String>,
    }
    #[derive(Serialize)]
    struct Series<'a> {
        bars: &'a RawValue,
        source: Option<String>,
        bar_providers: BTreeSet<String>,
        adjustment: Option<String>,
        session: &'static str,
        market_sources: &'a RawValue,
    }
    let (bars, market_sources): (&RawValue, &RawValue) = serde_json::from_slice(raw).ok()?;
    let route: Value = serde_json::from_str(market_sources.get()).ok()?;
    let history = serde_json::from_str::<Vec<Bar>>(bars.get()).ok()?;
    let last = history.last();
    let present = |v: &str| !v.is_empty();
    let source = route["history"]
        .as_str()
        .filter(|v| present(v))
        .map(str::to_owned)
        .or_else(|| last?.provider.clone());
    let adjustment = last
        .and_then(|b| b.adjustment.as_deref())
        .filter(|v| present(v))
        .or_else(|| route["adjustment"].as_str())
        .filter(|v| present(v))
        .map(str::to_uppercase);
    let bar_providers = history
        .into_iter()
        .filter_map(|b| b.provider)
        .filter(|v| present(v))
        .collect();
    serde_json::to_vec(&Series {
        bars,
        source,
        bar_providers,
        adjustment,
        session: "regular",
        market_sources,
    })
    .ok()
}

fn health(db: &Path, raw: &[u8]) -> Option<Vec<u8>> {
    let (mut data, running): (IndexMap<String, Box<RawValue>>, bool) =
        serde_json::from_slice(raw).ok()?;
    let mut db =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .ok()?;
    let tx = db.transaction().ok()?;
    let last: String = tx
        .query_row(
            "SELECT json_quote(coalesce(MAX(json_extract(payload,'$.finished')),0))
        FROM scan_jobs WHERE json_extract(payload,'$.status')='completed'",
            [],
            |r| r.get(0),
        )
        .ok()?;
    let mut stmt = tx
        .prepare(nas_market_storage::scan_schedule::MONITORS)
        .ok()?;
    let mut errors = Vec::new();
    let mut count = 0;
    for row in stmt.query_map([], |row| row.get::<_, String>(0)).ok()? {
        let m: Value = serde_json::from_str(&row.ok()?).ok()?;
        count += 1;
        if m["last_error"].as_str().is_some_and(|v| !v.is_empty()) {
            errors.push(json!({"id":m["id"],"error":m["last_error"]}));
        }
    }
    data.insert(
        "scheduler_running".into(),
        serde_json::value::to_raw_value(&running).ok()?,
    );
    data.insert(
        "last_successful_scan".into(),
        RawValue::from_string(last).ok()?,
    );
    data.insert(
        "monitor_count".into(),
        serde_json::value::to_raw_value(&count).ok()?,
    );
    data.insert(
        "errors".into(),
        serde_json::value::to_raw_value(&errors).ok()?,
    );
    serde_json::to_vec(&data).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_inbox_uses_exact_cursor_requests_and_schema_fallback() {
        const PATH: &str = "/api/scanner/inbox";
        for (method, query, expected) in [
            (Method::GET, "", json!(["inbox", [0, 0]])),
            (Method::GET, "field=clear&cursor=2", json!(["inbox", [0, 0]])),
            (Method::POST, "field=read&cursor=17", json!(["inbox", [17, 0]])),
            (Method::POST, "field=clear&cursor=9007199254740991",
                json!(["inbox", [9007199254740991_i64, 9007199254740991_i64]])),
            (Method::POST, "field=read&field=clear&cursor=2&cursor=3",
                json!(["inbox", [3, 3]])),
        ] {
            let result = Query::parse(&method, PATH, query).unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&result.request).unwrap(), expected);
            assert!(matches!(result.shape, Shape::Direct));
            assert!(result.cache.is_none());
        }
        for query in [
            "",
            "cursor=2",
            "field=read",
            "field=READ&cursor=2",
            "field=read&cursor=0",
            "field=read&cursor=-1",
            "field=read&cursor=9007199254740992",
            "field=read&cursor=9223372036854775808",
            "field=read&cursor=1.0",
            "field=read&cursor=+1",
            "field=read&cursor=%2B1",
            "field=read&cursor=1e0",
            "field=read&cursor=2&cursor=bad",
        ] {
            assert!(Query::parse(&Method::POST, PATH, query).is_none(), "{query}");
        }
        assert!(Query::parse(&Method::PUT, PATH, "").is_none());
        for method in [Method::GET, Method::POST] {
            assert!(Query::parse(&method, "/api/v1/inbox", "field=read&cursor=1").is_none());
        }
    }

    #[test]
    fn bars_preserve_prices_and_use_last_adjustment() {
        let raw=br#"[[{"provider":"z","close":1.23000000000000001},{"provider":"a","adjustment":"none"}],{"history":"cache","adjustment":"qfq"}]"#;
        let output = bars(raw).unwrap();
        assert!(std::str::from_utf8(&output)
            .unwrap()
            .contains("1.23000000000000001"));
        let data: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(data["source"], "cache");
        assert_eq!(data["bar_providers"], json!(["a", "z"]));
        assert_eq!(data["adjustment"], "NONE");
        assert_eq!(data["session"], "regular");
    }

    #[test]
    fn sector_filter_keeps_page_and_row_metadata() {
        let raw = r#"{"page":"next","rows":[{"name":"电子","symbol":"SH.BK02","net":4},{"name":"银行","symbol":"SH.BK01"}]}"#;
        let output = filter(raw.as_bytes(), "bk02").unwrap();
        let data: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(data["page"], "next");
        assert_eq!(
            data["rows"],
            json!([{"name":"电子","symbol":"SH.BK02","net":4}])
        );
    }
}
