//! Opt-in only until the deployed image passes full private-socket parity.
use crate::chart_http::Body;
use hyper::body::Body as _;
use hyper::{Method, Request};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub fn enabled() -> bool {
    std::env::var("NAS_MARKET_CANONICAL_READS").as_deref() == Ok("1")
}
pub fn target(path: &str) -> bool {
    matches!(
        path,
        "/api/radar/liquidity"
            | "/api/v1/chan"
            | "/api/market-analysis/structure"
            | "/api/trade/market-analysis/structure"
    )
}
pub fn eligible(req: &Request<Body>) -> bool {
    req.method() == Method::GET
        && req.body().size_hint().exact() == Some(0)
        && [
            "authorization",
            "cookie",
            "host",
            "origin",
            "sec-fetch-site",
            "content-length",
            "transfer-encoding",
            "x-forwarded-proto",
        ]
        .iter()
        .all(|name| req.headers().get_all(*name).iter().count() <= 1)
        && !req.headers().contains_key("upgrade")
        && !req.headers().contains_key("transfer-encoding")
}

pub fn params<'a>(raw: &'a str, keys: &[&str]) -> Option<HashMap<&'a str, &'a str>> {
    let mut out = HashMap::new();
    if !raw.is_empty() {
        for field in raw.split('&') {
            let (key, value) = field.split_once('=')?;
            if !keys.contains(&key)
                || value.is_empty()
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                || out.insert(key, value).is_some()
            {
                return None;
            }
        }
    }
    Some(out)
}
pub fn structure(raw: &str, scoped: bool) -> Option<serde_json::Value> {
    let keys = [
        "symbol",
        "period",
        "mode",
        "adjustment",
        "six",
        "context",
        "chan_policy",
        "overlay",
    ];
    let p = params(raw, &keys[..if scoped { 6 } else { 8 }])?;
    let get = |k| p.get(k).copied();
    let symbol = get("symbol")?;
    let period = get("period")?;
    let mode = get("mode").unwrap_or("regular");
    let adjust = get("adjustment");
    if symbol.len() > 32
        || !nas_market_storage::scan_scope::radar_symbol(symbol, true)
        || !nas_market_settings::analysis::PERIODS.contains(&period)
        || !matches!(mode, "regular" | "extended" | "all")
        || adjust.is_some_and(|a| a != "none")
    {
        return None;
    }
    let six = crate::http_reply::boolean(get("six").unwrap_or("false"))?;
    let context = crate::http_reply::boolean(get("context").unwrap_or("false"))?;
    if scoped {
        return Some(serde_json::json!([
            "chan",
            [symbol, period, mode, adjust, six, context]
        ]));
    }
    let policy = get("chan_policy").unwrap_or("balanced");
    if !matches!(policy, "early" | "balanced" | "strict") {
        return None;
    }
    let overlay = crate::http_reply::boolean(get("overlay").unwrap_or("false"))?;
    Some(serde_json::json!([
        "structure",
        [symbol, period, mode, adjust, six, policy, overlay, context]
    ]))
}

// Fixed cardinality, never records requests, identifiers, tokens, or payloads.
// A periodic aggregate is emitted after each 256 observed target outcomes.
// Separate gateway and chart hops must not be summed as unique user requests.
#[derive(Clone, Copy)]
pub enum Outcome {
    Disabled,
    Compatibility,
    AuthRejected,
    Worker2xx,
    Worker4xx,
    WorkerOther,
    WorkerError,
}
impl Outcome {
    pub fn reply(code: u16) -> Self {
        match code {
            200..=299 => Self::Worker2xx,
            400..=499 => Self::Worker4xx,
            _ => Self::WorkerOther,
        }
    }
}
static COUNTS: [[AtomicU64; 7]; 4] = [const { [const { AtomicU64::new(0) }; 7] }; 4];
static TOTAL: AtomicU64 = AtomicU64::new(0);
pub fn compatibility(path: &str) {
    if target(path) {
        observe(
            path,
            if enabled() {
                Outcome::Compatibility
            } else {
                Outcome::Disabled
            },
        );
    }
}
pub fn observe(path: &str, outcome: Outcome) {
    if !target(path) || std::env::var("NAS_MARKET_ROUTE_AUDIT").as_deref() != Ok("1") {
        return;
    }
    let index = match path {
        "/api/radar/liquidity" => 0,
        "/api/v1/chan" => 1,
        "/api/market-analysis/structure" => 2,
        "/api/trade/market-analysis/structure" => 3,
        _ => return,
    };
    COUNTS[index][outcome as usize].fetch_add(1, Ordering::Relaxed);
    if TOTAL.fetch_add(1, Ordering::Relaxed) % 256 == 255 {
        let counts = COUNTS
            .each_ref()
            .map(|row| row.each_ref().map(|n| n.load(Ordering::Relaxed)));
        eprintln!("canonical_read_audit cumulative rows=liquidity,chan,chart_structure,trade_structure columns=disabled,compatibility,auth_rejected,worker_2xx,worker_4xx,worker_other,worker_error counts={counts:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audit_cardinality_and_opt_in() {
        let before = TOTAL.load(Ordering::Relaxed);
        let count_before = COUNTS[0][Outcome::Worker2xx as usize].load(Ordering::Relaxed);
        observe("/api/radar/liquidity", Outcome::reply(200));
        observe("/api/unknown/private-fixture", Outcome::reply(200));
        let delta = if std::env::var("NAS_MARKET_ROUTE_AUDIT").as_deref() == Ok("1") {
            1
        } else {
            0
        };
        assert_eq!(TOTAL.load(Ordering::Relaxed) - before, delta);
        assert_eq!(
            COUNTS[0][Outcome::Worker2xx as usize].load(Ordering::Relaxed) - count_before,
            delta
        );
        assert!(matches!(Outcome::reply(422), Outcome::Worker4xx));
        assert!(matches!(Outcome::reply(503), Outcome::WorkerOther));
    }

    #[test]
    fn canonical_frames_and_conservative_fallback() {
        assert_eq!(
            structure("symbol=US.QQQ&period=1m", false).unwrap(),
            serde_json::json!([
                "structure",
                ["US.QQQ", "1m", "regular", null, false, "balanced", false, false]
            ])
        );
        assert_eq!(
            structure(
                "symbol=US.QQQ&period=1m&six=YES&context=1&adjustment=none",
                true
            )
            .unwrap(),
            serde_json::json!(["chan", ["US.QQQ", "1m", "regular", "none", true, true]])
        );
        for suffix in [
            "&symbol=US.A",
            "&context=%31",
            "&context=+1",
            "&overlay=true",
            "&chan_policy=strict",
            "&foo=1",
            "&adjustment=qfq",
            "&six=2",
            "&mode=x",
            "&context=",
            "&",
        ] {
            assert!(
                structure(&format!("symbol=US.QQQ&period=1m{suffix}"), true).is_none(),
                "{suffix}"
            );
        }
        assert!(params("market=CN&page=flows", &["market"]).is_none());
    }
}
