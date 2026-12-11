//! HTTPS operator management of the scoped scanner credentials.
use crate::{http_reply::Reply, scanner_tokens};
use hyper::Method;
use indexmap::IndexMap;
use nas_market_trading::scopes::ALLOWED;
use rusqlite::{Connection, OpenFlags};
use serde_json::value::RawValue;
use std::{path::Path, time::Duration};

pub enum Action {
    List,
    Create,
    Revoke(String),
}
impl Action {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let tail = path.strip_prefix("/api/trade/api-management/tokens")?;
        match (method, tail) {
            (&Method::GET, "") => Some(Self::List),
            (&Method::POST, "") => Some(Self::Create),
            (&Method::DELETE, p) => p
                .strip_prefix('/')
                .filter(|s| !s.is_empty() && !s.contains('/'))
                .map(|s| Self::Revoke(s.into())),
            _ => None,
        }
    }

    pub fn run(self, path: &Path, bytes: &[u8]) -> Option<Reply> {
        let invalid = || Reply::detail(422, "请求字段或格式不正确");
        let mut body: IndexMap<String, Box<RawValue>> = IndexMap::new();
        if matches!(self, Self::Create) {
            body = serde_json::from_slice(bytes).ok()?;
            let Some(name) = body
                .get("name")
                .and_then(|v| serde_json::from_str::<String>(v.get()).ok())
            else {
                return Some(invalid());
            };
            if !(1..=100).contains(&name.chars().count()) {
                return Some(invalid());
            }
            if let Some(scopes) = body.get("scopes") {
                let Ok(items) = serde_json::from_str::<Vec<String>>(scopes.get()) else {
                    return Some(invalid());
                };
                if items.is_empty() || items.len() > ALLOWED.len() {
                    return Some(invalid());
                }
                if items.iter().any(|v| !ALLOWED.contains(&v.as_str())) {
                    return Some(Reply::detail(422, "权限无效"));
                }
            }
            let trimmed = name
                .trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c));
            body.insert(
                "name".into(),
                serde_json::value::to_raw_value(if trimmed.is_empty() { "API" } else { trimmed })
                    .ok()?,
            );
        }
        let result = (|| -> rusqlite::Result<Option<Reply>> {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            db.busy_timeout(Duration::from_secs(10))?;
            match self {
                Self::List => scanner_tokens::list(&db, true),
                Self::Create => scanner_tokens::issue(&db, &body),
                Self::Revoke(id) => {
                    let changed =
                        db.execute("UPDATE scan_tokens SET revoked=1 WHERE id=?", [id])?;
                    Ok(Some(if changed == 0 {
                        Reply::detail(404, "凭证不存在")
                    } else {
                        Reply {
                            code: 200,
                            json: r#"{"ok":true}"#.into(),
                        }
                    }))
                }
            }
        })();
        result.unwrap_or_else(|_| Some(Reply::detail(503, "API 凭证库暂不可用")))
    }
}
