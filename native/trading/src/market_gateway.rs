//! Public-market request policy, drawing token storage and browser entry markup.
use crate::{publish, random, URL_SAFE_NO_PAD};
use base64::Engine;
use std::{fs, io, path::Path};
use subtle::ConstantTimeEq;

pub enum Access {
    Allow,
    Drawing,
    Denied(u16, &'static str),
}

pub fn authorize(
    method: &str,
    path: &str,
    origin: &str,
    base: &str,
    site: &str,
    trusted: bool,
) -> Access {
    let protect_write = path == "/api/settings/theme"
        || ["/api/scanner/", "/api/review/", "/api/market-analysis/"]
            .iter()
            .any(|prefix| path.starts_with(prefix));
    if protect_write
        && !matches!(method, "GET" | "HEAD" | "OPTIONS")
        && (site == "cross-site" || (!origin.is_empty() && origin != base && site != "same-origin"))
    {
        return Access::Denied(403, "请从 NAS Market 页面发起操作");
    }
    if path.starts_with("/api/drawings/") {
        return Access::Drawing;
    }
    if !trusted && !path.starts_with("/api/v1/") {
        return Access::Denied(401, "登录后访问");
    }
    Access::Allow
}

pub fn drawing_token(configured: &str, path: &Path) -> io::Result<String> {
    let valid = |s: &str| {
        if s.chars().count() >= 32 {
            s.to_owned()
        } else {
            String::new()
        }
    };
    if !configured.is_empty() {
        return Ok(valid(configured));
    }
    let read = || {
        fs::read_to_string(path).map(|v| {
            valid(v.trim_matches(|c: char| {
                c.is_whitespace() || ('\u{001c}'..='\u{001f}').contains(&c)
            }))
        })
    };
    match read() {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        other => return other,
    }
    let root = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid drawing token path"))?;
    fs::create_dir_all(root)?;
    publish(
        root,
        name,
        URL_SAFE_NO_PAD.encode(random::<40>()?).as_bytes(),
    )?;
    read()
}

pub fn bearer_matches(header: &str, token: &str) -> bool {
    !token.is_empty()
        && bool::from(
            header
                .as_bytes()
                .ct_eq(format!("Bearer {token}").as_bytes()),
        )
}

pub fn public_html(html: &str, lan: &str, public: &str) -> String {
    fn escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#x27;")
    }
    let entry = format!(
        "<html data-market-entry=\"public\" data-lan-origin=\"{}\" data-public-origin=\"{}\" ",
        escape(lan),
        escape(public)
    );
    html.replacen("<html ", &entry, 1)
}

fn quote(text: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for &b in text.as_bytes() {
        match b {
            b' ' => result.push('+'),
            b'-' | b'_' | b'.' | b'~' => result.push(b as char),
            b if b.is_ascii_alphanumeric() => result.push(b as char),
            _ => {
                let _ = write!(result, "%{b:02X}");
            }
        }
    }
    result
}

pub fn chart_url(symbol: &str, period: &str, mode: &str, origin: &str) -> String {
    let mut link = format!(
        "{origin}/chart?symbol={}&period={}",
        quote(symbol),
        quote(period)
    );
    if symbol.starts_with("US.") && period.ends_with('m') && matches!(mode, "all" | "extended") {
        link.push_str("&mode=");
        link.push_str(mode);
    }
    link
}

pub fn trading_url(lan: &str, public: &str, local_host: bool) -> Option<String> {
    let origin = if local_host && !lan.is_empty() {
        lan
    } else {
        public
    };
    (!origin.is_empty()).then(|| format!("{origin}/trade"))
}
