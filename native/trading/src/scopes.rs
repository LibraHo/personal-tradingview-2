//! Bearer tokens for the read-only market, scanner and journal API.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::io;

pub const ALLOWED: [&str; 5] = ["read", "manage", "tokens", "review:read", "review:write"];

pub fn issue() -> io::Result<(String, String, String)> {
    let token = URL_SAFE_NO_PAD.encode(crate::random::<40>()?);
    let mut id = crate::random::<16>()?;
    id[6] = (id[6] & 0x0f) | 0x40;
    id[8] = (id[8] & 0x3f) | 0x80;
    let digest = crate::gateway::owner(&token);
    Ok((hex::encode(id), token, digest))
}

pub fn required(method: &str, path: &str, review: bool) -> &'static str {
    if review {
        if method == "GET" {
            "review:read"
        } else {
            "review:write"
        }
    } else if path.contains("/tokens") {
        "tokens"
    } else if method == "GET" {
        "read"
    } else {
        "manage"
    }
}

pub fn inventory(source: &str, path: &str, method: &str) -> Option<(&'static str, String)> {
    if !(path.starts_with("/api/") || path == "/health")
        || !matches!(
            method,
            "get" | "post" | "put" | "patch" | "delete" | "head" | "options"
        )
    {
        return None;
    }
    if path.starts_with("/api/v1/") {
        let review = path.starts_with("/api/v1/review/");
        let scope = required(&method.to_ascii_uppercase(), path, review);
        return Some((
            if review {
                "OpenClaw / 每日复盘"
            } else {
                "OpenClaw / 数据与扫描"
            },
            format!("Bearer · {scope}"),
        ));
    }
    if path.starts_with("/api/drawings/") {
        return Some(("画线", "独立画线 Bearer".into()));
    }
    if source == "https" {
        let category = if path.starts_with("/api/trade/api-management") {
            "API 管理"
        } else {
            "交易与安全入口"
        };
        let auth = if matches!(
            path,
            "/health" | "/api/trade/auth" | "/api/trade/login" | "/api/trade/setup"
        ) {
            "公开入口 / 登录流程"
        } else if matches!(method, "get" | "head") {
            "HTTPS 登录会话"
        } else {
            "HTTPS 登录会话 + CSRF"
        };
        return Some((category, auth.into()));
    }
    Some((
        "行情与浏览器工作区",
        "可信内网浏览器接口；HTTPS 入口需登录".into(),
    ))
}
