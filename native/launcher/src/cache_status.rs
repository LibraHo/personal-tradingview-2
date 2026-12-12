//! Cache totals and scoped series from one SQLite snapshot.
use crate::chart_http::{response, Body};
use hyper::{Response, StatusCode};
use nas_market_history::{lifecycle, Value};
use nas_market_storage::monitor_clock::{local, market_zone};
use serde::Serialize;
use std::{collections::HashMap, path::Path};

pub(crate) const PERIODS: [&str; 10] = [
    "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
];

#[derive(Serialize)]
struct Totals {
    storage: &'static str,
    total_bars: i64,
    bytes: u64,
    intraday_retention_days: i64,
    daily_retention_days: i64,
    long_retention_days: i64,
    series: Vec<Series>,
}

#[derive(Serialize)]
struct Series {
    symbol: String,
    period: String,
    mode: String,
    count: i64,
    oldest: i64,
    newest: i64,
}

fn series(row: Vec<Value>) -> Option<Series> {
    let [Value::Text(symbol), Value::Text(period), Value::Text(mode), Value::Integer(count), Value::Integer(oldest), Value::Integer(newest)] =
        <[Value; 6]>::try_from(row).ok()?
    else {
        return None;
    };
    Some(Series {
        symbol,
        period,
        mode,
        count,
        oldest,
        newest,
    })
}

pub(crate) fn revision(
    provider: &str,
    adjustment: &str,
    us: bool,
    period: &str,
    now: f64,
    label: &str,
) -> Option<String> {
    let revision = if adjustment == "qfq" {
        match std::env::var("NAS_MARKET_SNAPSHOT_DATE") {
            Ok(date) => date,
            Err(_) => local(now, market_zone(us))?.date_naive().to_string(),
        }
    } else {
        "stable".into()
    };
    let prefix = if us && provider == "opend" && matches!(period, "120m" | "240m") {
        format!("hours2-{label}-")
    } else {
        String::new()
    };
    Some(format!("{provider}/{adjustment}/{prefix}{revision}"))
}

// A dynamic provider can vary cache_revision per symbol and is deliberately
// absent from the launcher's built-in route manifest.
fn scopes(
    feed: &str,
    us: bool,
    now: f64,
    label: &str,
) -> Option<(HashMap<String, String>, Vec<String>)> {
    let routes: serde_json::Value = serde_json::from_str(feed).ok()?;
    let route = &routes[if us { "US" } else { "CN" }];
    let provider = route["history"].as_str()?;
    let adjustment = route["adjustment"].as_str()?;
    if !(matches!(provider, "opend" | "disabled" | "tencent_archive")
        || provider.starts_with("alpaca_"))
    {
        return None;
    }
    let mut by_period = HashMap::new();
    let mut order = Vec::new();
    for period in PERIODS {
        let scope = revision(provider, adjustment, us, period, now, label)?;
        if !order.contains(&scope) {
            order.push(scope.clone())
        }
        by_period.insert(period.to_string(), scope);
    }
    Some((by_period, order))
}

pub fn read(
    path: &Path,
    query: &str,
    retention: [i64; 3],
    feed: Option<&str>,
) -> Option<Response<Body>> {
    let symbol = form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| key == "symbol")
        .map(|(_, value)| value)
        .last();
    let (code, by_period, order) = if let Some(symbol) = symbol {
        if !symbol.is_ascii() {
            return None;
        }
        let code = symbol.to_ascii_uppercase();
        if !nas_market_storage::scan_scope::radar_symbol(&code, true) {
            return Some(response(
                StatusCode::BAD_REQUEST,
                "application/json",
                r#"{"detail":"股票代码无效"}"#,
            ));
        }
        let label = std::env::var("OPENING_RANGE_BAR_LABEL").unwrap_or_else(|_| "end".into());
        let (by_period, order) = scopes(
            feed?,
            code.starts_with("US."),
            crate::trade_http::now(),
            &label,
        )?;
        (code, by_period, order)
    } else {
        (String::new(), HashMap::new(), Vec::new())
    };
    let (total_bars, table) = lifecycle::status(path, &code, &by_period, &order).ok()?;
    let [intraday_retention_days, daily_retention_days, long_retention_days] = retention;
    let body = Totals {
        storage: "NAS SQLite",
        total_bars,
        bytes: lifecycle::database_bytes(path).ok()?,
        intraday_retention_days,
        daily_retention_days,
        long_retention_days,
        series: table.rows.into_iter().map(series).collect::<Option<_>>()?,
    };
    Some(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(&body).ok()?,
    ))
}
