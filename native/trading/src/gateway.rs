//! HTTP route admission and the single-operator session for the TLS gateway.
use std::collections::VecDeque;
use subtle::ConstantTimeEq;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub owner: String,
    pub csrf: String,
    pub expires: f64,
}

#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sessions {
    current: Option<Session>,
    attempts: VecDeque<f64>,
}

/// Both the public listener and the framework route apply this before
/// submitting a command. Credentials are never part of the validation error.
pub fn validate_unlock(source: &str, id: &str, confirm: &str) -> Result<(), (u16, &'static str)> {
    if id.is_empty()
        || id.len() > 96
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err((422, "请求字段或格式不正确"));
    }
    if source == "opend" && (id.len() > 25 || !id.bytes().all(|b| b.is_ascii_digit())) {
        return Err((422, "OpenD 账号格式无效"));
    }
    if confirm != "UNLOCK REAL" {
        return Err((400, "请确认本次实盘账号"));
    }
    Ok(())
}

pub fn browser_origin(origin: &str, host: &str, public: &str) -> bool {
    !origin.is_empty() && (origin == public || origin.strip_prefix("https://") == Some(host))
}

pub fn owner(cookie: &str) -> String {
    crate::sha256_hex(cookie.as_bytes())
}

/// The browser receives the opaque cookie and CSRF nonce. Only the cookie hash
/// enters the shared session store.
pub fn new_credentials() -> std::io::Result<(String, String)> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    Ok((
        URL_SAFE_NO_PAD.encode(crate::random::<32>()?),
        URL_SAFE_NO_PAD.encode(crate::random::<32>()?),
    ))
}

pub enum Access {
    Public,
    DrawingToken,
    Session(String),
    Denied(u16, &'static str),
}

pub struct Request<'a> {
    pub scheme: &'a str,
    pub method: &'a str,
    pub path: &'a str,
    pub length: Option<u32>,
    pub origin: &'a str,
    pub host: &'a str,
    pub public_origin: &'a str,
    pub cross_site: bool,
    pub cookie: &'a str,
    pub csrf: &'a str,
}

impl Sessions {
    pub fn admit(&mut self, now: f64) -> bool {
        while self.attempts.front().is_some_and(|t| now - t > 300.) {
            self.attempts.pop_front();
        }
        if self.attempts.len() >= 10 {
            return false;
        }
        self.attempts.push_back(now);
        true
    }
    pub fn replace(&mut self, owner: String, csrf: String, now: f64) {
        self.current = Some(Session {
            owner,
            csrf,
            expires: now + 8. * 3600.,
        });
        self.attempts.clear();
    }
    pub fn valid(&self, owner: &str, now: f64) -> Option<&Session> {
        self.current
            .as_ref()
            .filter(|s| s.owner == owner && s.expires > now)
    }
    pub fn revoke(&mut self, owner: &str) {
        if self.current.as_ref().is_some_and(|s| s.owner == owner) {
            self.current = None;
        }
    }
    pub fn expire(&mut self, now: f64) {
        if self.current.as_ref().is_some_and(|s| s.expires <= now) {
            self.current = None;
        }
    }
    pub fn authorize(&self, req: Request<'_>, now: f64) -> Access {
        use Access::*;
        if req.scheme != "https" {
            return Denied(426, "交易页面必须使用 HTTPS");
        }
        let Some(length) = req.length else {
            return Denied(400, "请求长度无效");
        };
        let review =
            req.path.starts_with("/api/market/review/") || req.path.starts_with("/api/v1/review/");
        let limit = req
            .path
            .strip_prefix("/api/market/")
            .and_then(|path| crate::chart_proxy::workspace_limit(req.method, path))
            .unwrap_or(if review { 524_288 } else { 32_768 });
        if length as usize > limit {
            return Denied(413, "请求过大");
        }
        if req.path.starts_with("/api/drawings/") {
            return DrawingToken;
        }
        // These routes authenticate inside their dedicated agent API.
        if req.path.starts_with("/api/v1/") {
            return Public;
        }
        let read = matches!(req.method, "GET" | "HEAD");
        if !read && req.method != "OPTIONS" {
            let known = browser_origin(req.origin, req.host, req.public_origin);
            if !known || req.cross_site {
                return Denied(403, "请从交易页面发起操作");
            }
        }
        if !req.path.starts_with("/api/")
            || matches!(
                req.path,
                "/api/trade/auth" | "/api/trade/login" | "/api/trade/setup"
            )
            || (req.path == "/api/market/settings/theme" && matches!(req.method, "GET" | "PUT"))
        {
            return Public;
        }
        let key = owner(req.cookie);
        let Some(session) = self.valid(&key, now) else {
            return Denied(401, "请先登录交易平台");
        };
        if !read && !bool::from(session.csrf.as_bytes().ct_eq(req.csrf.as_bytes())) {
            return Denied(403, "登录状态已变化，请刷新页面");
        }
        Session(key)
    }
}
