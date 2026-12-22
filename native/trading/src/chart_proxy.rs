//! Forwarding policy between the TLS trading gateway and the chart service.
//! The socket transport receives only the headers permitted for this route.
pub struct Forward {
    pub prefix: &'static str,
    pub max_bytes: usize,
    pub timeout: u32,
    pub offline: &'static str,
    pub authorization: bool,
    pub optional_header: &'static str,
    pub challenge: bool,
}

// Workspace saves include both markets, watchlists, indicators and all drawings.
// Match the HTTPS admission limit to the forwarded body limit.
pub(crate) fn workspace_limit(method: &str, path: &str) -> Option<usize> {
    (method == "PUT" && path == "settings/workspace").then_some(512 * 1024)
}

fn id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn review_day(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn ledger(method: &str, path: &[&str]) -> bool {
    match (method, path) {
        ("GET", ["autofill", "history"] | ["book" | "backlinks" | "broker" | "opend"]) => true,
        ("GET", ["plans" | "fills", key]) | ("GET", ["plans", key, "daily" | "bars"]) => id(key),
        (
            "POST",
            ["autofill" | "plans" | "fills" | "positions" | "reconcile"]
            | ["broker" | "opend", "sync"],
        ) => true,
        ("PUT" | "DELETE", ["plans", key]) | ("PUT", ["fills", key, "review"]) => id(key),
        ("PUT" | "DELETE", ["plans", key, "fills", fill]) => id(key) && id(fill),
        _ => false,
    }
}

fn review(method: &str, path: &[&str]) -> bool {
    match (method, path) {
        (_, ["review", "ledger", tail @ ..]) => ledger(method, tail),
        ("GET", ["review", "dashboard" | "export"]) | ("POST", ["review", "rules"]) => true,
        ("PUT", ["review", "rules", key]) => {
            (1..=64).contains(&key.len())
                && key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        }
        ("PUT", ["review", "weeks" | "days", date]) => review_day(date),
        _ => false,
    }
}

fn setting(method: &str, path: &[&str]) -> bool {
    if !matches!(method, "GET" | "PUT") {
        return false;
    }
    match path {
        ["settings", "workspace" | "templates" | "theme"] => true,
        ["settings", v] => v.strip_prefix("depth-US.").is_some_and(|s| {
            (1..=12).contains(&s.len())
                && s.as_bytes()[0].is_ascii_uppercase()
                && s.bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'.')
        }),
        _ => false,
    }
}

fn market(method: &str, path: &str, parts: &[&str]) -> bool {
    if setting(method, parts) {
        return true;
    }
    if let ["scanner", "watchlists" | "scope-preview" | "plans" | "jobs" | "monitors" | "events" | "health", tail @ ..] =
        parts
    {
        match tail {
            [] => return true,
            [key] | [key, "copy" | "run" | "results" | "cancel" | "start" | "pause" | "resume"]
                if id(key) =>
            {
                return true
            }
            _ => {}
        }
    }
    if let ["scanner", "jobs", key, "retry"] = parts {
        return method == "POST" && id(key);
    }
    match method {
        "GET" => matches!(
            path,
            "scanner/push-profiles"
                | "status"
                | "cache/status"
                | "trading-config"
                | "depth"
                | "symbols/names"
                | "symbols/search"
                | "quotes"
                | "chips/summary"
                | "active-pressure"
                | "order-flow"
                | "capital-flow"
                | "classified-vwap"
                | "option-profile"
                | "bars"
                | "bars/older"
                | "bars/window"
                | "chart/time-grid"
                | "indicators"
                | "opening-range"
                | "radar/catalog"
                | "radar/members"
                | "radar/heatmap"
                | "radar/emotion"
                | "radar/analytics"
                | "radar/limit-up"
        ),
        "POST" => matches!(
            path,
            "scanner/stock-watches"
                | "quote/retry"
                | "python-indicator/validate"
                | "python-indicator"
                | "watchlists/import"
                | "watchlists/import-moomoo"
                | "strategy/evaluate"
        ),
        _ => false,
    }
}

pub fn route(group: &str, method: &str, path: &str) -> Option<Forward> {
    let mut data = Forward {
        prefix: "/api/",
        max_bytes: 32768,
        timeout: 30,
        offline: "行情服务暂不可用",
        authorization: false,
        optional_header: "Idempotency-Key",
        challenge: false,
    };
    match group {
        "market" => {
            let parts: Vec<_> = path.split('/').collect();
            if review(method, &parts) {
                data.max_bytes = 524288;
                if path == "review/ledger/autofill" {
                    data.timeout = 225;
                }
            } else if let Some(limit) = workspace_limit(method, path) {
                data.max_bytes = limit;
            } else if !market(method, path, &parts) {
                return None;
            }
        }
        "agent" => {
            data.prefix = "/api/v1/";
            data.timeout = 180;
            data.authorization = true;
            data.offline = "扫描服务暂不可用";
            if path.starts_with("review/") {
                data.max_bytes = 524288;
                data.offline = "复盘服务暂不可用";
                data.challenge = true;
            }
        }
        "drawing" => {
            let allowed = match (path, method) {
                ("capabilities", "GET") | ("objects", "GET" | "POST") | ("visibility", "PUT") => {
                    true
                }
                (_, "PATCH" | "DELETE") => path.strip_prefix("objects/").is_some_and(|id| {
                    (1..=128).contains(&id.len())
                        && id.bytes().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'-')
                        })
                }),
                _ => false,
            };
            if !allowed {
                return None;
            }
            data.prefix = "/api/drawings/";
            data.timeout = 10;
            data.offline = "画线服务暂不可用";
            data.authorization = true;
            data.optional_header = "If-Match";
        }
        _ => return None,
    }
    Some(data)
}
