//! Cache totals from the same SQLite snapshot used by the per-series reader.
use crate::chart_http::{response, Body};
use hyper::{Response, StatusCode};
use nas_market_history::lifecycle;
use serde::Serialize;
use std::{collections::HashMap, path::Path};

#[derive(Serialize)]
struct Totals {
    storage: &'static str,
    total_bars: i64,
    bytes: u64,
    intraday_retention_days: i64,
    daily_retention_days: i64,
    long_retention_days: i64,
    series: [(); 0],
}

pub fn read(path: &Path, query: &str, retention: [i64; 3]) -> Option<Response<Body>> {
    let symbol = form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| key == "symbol")
        .map(|(_, value)| value)
        .last();
    if let Some(symbol) = symbol {
        // Provider revisions depend on the live routing configuration, and non-ASCII
        // identifiers must use the runtime's Unicode uppercase mapping.
        if !symbol.is_ascii()
            || nas_market_storage::scan_scope::radar_symbol(&symbol.to_ascii_uppercase(), true)
        {
            return None;
        }
        return Some(response(
            StatusCode::BAD_REQUEST,
            "application/json",
            r#"{"detail":"股票代码无效"}"#,
        ));
    }
    let (total_bars, _) = lifecycle::status(path, "", &HashMap::new(), &[]).ok()?;
    let [intraday_retention_days, daily_retention_days, long_retention_days] = retention;
    let body = Totals {
        storage: "NAS SQLite",
        total_bars,
        bytes: lifecycle::database_bytes(path).ok()?,
        intraday_retention_days,
        daily_retention_days,
        long_retention_days,
        series: [],
    };
    Some(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(&body).ok()?,
    ))
}
