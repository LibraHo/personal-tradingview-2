//! Deterministic chart retracement from the same cache snapshot as /api/bars.
use crate::chart_http::{response, Body};
use crate::chart_indicators::{Candle, CandleColumns};
use hyper::{Response, StatusCode};
use nas_market_history::Table;
use nas_market_indicators::swings::{chain, pivots, Anchor, EXTENSIONS, RETRACEMENTS};
use nas_market_storage::chart_grid::session_parts;
use serde_json::{json, Value};

pub const PATH: &str = "/api/market-analysis/fibonacci";
const LIMIT: i64 = 80;

pub fn window(us: bool, period: &str) -> Option<(i64, i64)> {
    let days = match period {
        "1mo" => (LIMIT + 1) * 31,
        "1w" => (LIMIT + 1) * 7,
        _ => {
            let per_day = if period == "1d" {
                1.
            } else {
                let width = period.strip_suffix('m')?.parse::<f64>().ok()?;
                ((if us { 390. } else { 240. }) / width).ceil()
            };
            (LIMIT as f64 / per_day * 7. / 5.).ceil() as i64 + 5
        }
    };
    Some((LIMIT, days))
}

pub fn calculate(
    table: Table,
    provider: &str,
    label: &str,
    us: bool,
    long: bool,
    mode: &str,
    stale: bool,
) -> Option<Response<Body>> {
    let columns = CandleColumns::new(&table)?;
    let mut bars = Vec::with_capacity(table.rows.len());
    for row in &table.rows {
        let bar = columns.read(row, provider)?;
        if !long {
            let (session, _, _) =
                session_parts(bar.stamp.checked_sub(i64::from(label == "end"))?, us)?;
            if mode == "regular" && session != "regular"
                || mode == "extended" && session == "overnight"
            {
                continue;
            }
        }
        bars.push(bar);
    }
    // The worker owns provider refresh and the distinction between an empty
    // cache, no valid session bars, and a failed request.
    bars.pop()?;
    bars.retain(|v| {
        v.stamp > 0
            && v.low > 0.
            && v.low <= v.open.min(v.close)
            && v.high >= v.open.max(v.close)
            && v.volume.is_none_or(|volume| volume >= 0.)
    });
    let fibonacci = grid(&bars)?;
    Some(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(&json!({"fibonacci": fibonacci,"stale":stale})).ok()?,
    ))
}

fn grid(bars: &[Candle]) -> Option<Value> {
    let wicks: Vec<_> = bars.iter().map(|bar| (bar.high, bar.low)).collect();
    let anchors = chain(&wicks, pivots(&wicks))?;
    let [.., start, end] = anchors.as_slice() else {
        return Some(Value::Null);
    };
    let point = |&(i, column): &Anchor| {
        let row = &bars[i];
        (row.stamp, if column == 2 { row.high } else { row.low })
    };
    let (from, a) = point(start);
    let (to, b) = point(end);
    let delta = b - a;
    let sign = if delta > 0. { 1. } else { -1. };
    let after = bars.iter().filter(|row| row.stamp > to);
    let intact = after.clone().all(|row| (row.close - a) * sign >= 0.);
    let breakout = after.last().is_some_and(|row| (row.close - b) * sign > 0.);
    let levels = RETRACEMENTS.map(|r| {
        let ratio = if r == 0. || r == 1. {
            json!(r as i32)
        } else {
            json!(r)
        };
        json!({"ratio":ratio, "price":b + (a-b)*r})
    });
    let mut extensions = Vec::new();
    for ratio in EXTENSIONS {
        let price = a + delta * ratio;
        if !price.is_finite() {
            return None;
        }
        if price > 0. {
            extensions.push(json!({"ratio":ratio,"price":price}));
        }
    }
    Some(json!({
        "points":[{"time":from,"price":a},{"time":to,"price":b}],
        "levels":levels,"extensions":extensions,
        "extend_by_default":!extensions.is_empty() && intact && breakout
    }))
}
