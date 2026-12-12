//! Read-only trade ledger and combined review export on the market listener.
use crate::{http_reply::Reply, review_routes::json_reply};
use chrono::NaiveDate;
use nas_market_storage::{
    ledger::{self, Detail, Page},
    review,
};
use rusqlite::Connection;
use serde_json::Value;
use std::{borrow::Cow, path::Path};

pub enum Route {
    Book,
    Plan(String),
    Fill(String),
    Daily(String),
    Bars(String),
    Links,
    Export,
    AutofillHistory,
}
impl Route {
    pub fn parse(path: &str) -> Option<Self> {
        Some(match path {
            "export" => Self::Export,
            "ledger/autofill/history" => Self::AutofillHistory,
            "ledger/book" => Self::Book,
            "ledger/backlinks" => Self::Links,
            p => {
                let mut parts = p.strip_prefix("ledger/")?.split('/');
                let (kind, id) = (parts.next()?, parts.next()?);
                if id.is_empty() {
                    return None;
                }
                let op = match (kind, parts.next()) {
                    ("plans", None) => Self::Plan(id.into()),
                    ("fills", None) => Self::Fill(id.into()),
                    ("plans", Some("bars")) => Self::Bars(id.into()),
                    ("plans", Some("daily")) => Self::Daily(id.into()),
                    _ => return None,
                };
                if parts.next().is_some() {
                    return None;
                }
                op
            }
        })
    }
}
pub(super) fn symbol(code: &str, market: &str) -> bool {
    let Some((venue, suffix)) = code.split_once('.') else {
        return false;
    };
    if market == "CN" {
        return matches!(venue, "SH" | "SZ" | "BJ")
            && suffix.len() == 6
            && suffix.bytes().all(|b| b.is_ascii_digit());
    }
    let bytes = suffix.as_bytes();
    if venue != "US"
        || !(1..=16).contains(&bytes.len())
        || !bytes[0].is_ascii_uppercase()
        || !bytes
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
    {
        return false;
    }
    // The book filter takes an underlying; option contract identifiers have a six-digit expiry and strike.
    !bytes
        .iter()
        .rposition(|b| matches!(b, b'C' | b'P'))
        .is_some_and(|i| {
            i >= 7
                && (1..=10).contains(&(bytes.len() - i - 1))
                && bytes[i - 6..i].iter().all(u8::is_ascii_digit)
                && bytes[i + 1..].iter().all(u8::is_ascii_digit)
        })
}
impl Route {
    pub fn read(
        &self,
        path: &Path,
        db: &mut Connection,
        market: &str,
        fields: &indexmap::IndexMap<Cow<'_, str>, Cow<'_, str>>,
    ) -> Option<rusqlite::Result<Option<Reply>>> {
        let get = |key: &str| fields.get(key).map(|v| v.as_ref());
        let limit = |default: usize, max: usize| {
            get("limit")
                .map_or(Some(default), |s| s.parse::<usize>().ok())
                .filter(|n| (1..=max).contains(n))
        };
        let schema = |db: &mut Connection| {
            if matches!(self, Self::Links | Self::Export) {
                review::ensure_schema(db)?
            }
            ledger::ensure_schema(db)
        };
        let (id, kind, missing) = match self {
            Self::AutofillHistory => {
                let id = get("request_id");
                if id.is_some_and(|v| v.len() != 32 || !v.bytes().all(|b| b.is_ascii_digit() || matches!(b,b'a'..=b'f'))) {
                    return None;
                }
                let code = get("symbol").filter(|s| !s.is_empty());
                if let Some(code) = code {
                    if !code.is_ascii() { return None; }
                    if !symbol(code, market) {
                        return Some(Ok(Some(Reply::detail(422, "请填写当前市场的标的代码"))));
                    }
                }
                return Some(schema(db).and_then(|_| autofill_history(path, market, code, id)));
            }
            Self::Book | Self::Export => {
                let mut page = Page {
                    market,
                    symbol: None,
                    kind: None,
                    limit: None,
                    offset: 0,
                };
                let export = if matches!(self, Self::Export) {
                    Some(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs_f64(),
                    )
                } else {
                    page.symbol = get("symbol");
                    page.kind = get("kind");
                    page.limit = Some(limit(200, 1000)?);
                    page.offset = get("offset")
                        .unwrap_or("0")
                        .parse::<i64>()
                        .ok()
                        .filter(|n| *n >= 0)?;
                    if page.kind.is_some_and(|k| !matches!(k, "stock" | "option")) {
                        return None;
                    }
                    if page
                        .symbol
                        .is_some_and(|s| !s.is_empty() && !symbol(s, market))
                    {
                        return Some(Ok(Some(Reply::detail(422, "请填写当前市场的标的代码"))));
                    }
                    None
                };
                return Some(
                    schema(db)
                        .and_then(|_| ledger::snapshot(path, page, export))
                        .map(|data| data.as_ref().map(json_reply)),
                );
            }
            Self::Links => {
                let id = get("id")?;
                if id.len() != 32
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                {
                    return None;
                }
                let fill = match get("kind")? {
                    "plan" => false,
                    "fill" => true,
                    _ => return None,
                };
                (id, Detail::References(fill), "未找到交易档案")
            }
            Self::Plan(id) => (id.as_str(), Detail::Plan, "计划不存在"),
            Self::Fill(id) => (id.as_str(), Detail::Fill, "成交不存在"),
            Self::Bars(id) => {
                let before = get("before").map_or(Some(1_i64 << 62), |s| {
                    s.parse::<i64>().ok().filter(|n| *n > 0)
                })?;
                (
                    id.as_str(),
                    Detail::Bars(before, limit(30, 365)?),
                    "计划不存在",
                )
            }
            Self::Daily(id) => {
                let before = get("before").unwrap_or("9999-12-31");
                NaiveDate::parse_from_str(before, "%Y-%m-%d")
                    .ok()
                    .filter(|d| {
                        d.to_string() == before && before >= "0001-01-01" && before <= "9999-12-31"
                    })?;
                (
                    id.as_str(),
                    Detail::Daily(before, limit(30, 365)?),
                    "计划不存在",
                )
            }
        };
        Some(
            schema(db)
                .and_then(|_| ledger::detail(path, market, id, kind))
                .map(|data| {
                    data.map(|v| {
                        if v == Value::Null {
                            Reply::detail(404, missing)
                        } else {
                            json_reply(&v)
                        }
                    })
                }),
        )
    }
}

fn autofill_history(path: &Path, market: &str, symbol: Option<&str>, id: Option<&str>) -> rusqlite::Result<Option<Reply>> {
    use nas_market_storage::{plan_fill, SqlValue};
    use std::time::{Duration, SystemTime};
    let Some(table) = plan_fill::history(path, 10000, market, symbol, id)? else { return Ok(None); };
    let cutoff = chrono::DateTime::<chrono::Utc>::from(SystemTime::now() - Duration::from_secs(240))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
    let mut items = Vec::with_capacity(table.rows.len());
    for values in table.rows {
        let mut row = indexmap::IndexMap::new();
        for (name, value) in table.names.iter().zip(values) {
            if name.starts_with("_sa") { continue; }
            let text = match value {
                SqlValue::Text(text) => Some(text),
                SqlValue::Null => None,
                _ => return Ok(None),
            };
            row.insert(name.as_str(), text);
        }
        if row.get("status").and_then(Option::as_deref) == Some("running") {
            let Some(start) = row.get("started").and_then(Option::as_deref) else {return Ok(None);};
            if start < cutoff.as_str() {
                row.insert("status", Some("unknown".to_owned()));
                row.insert("error", Some("服务尚未记录完成结果，可重新查询".to_owned()));
            }
        }
        items.push(row);
    }
    #[derive(serde::Serialize)]
    struct History<T> { items: T }
    Ok(Some(Reply { code: 200, json: serde_json::to_string(&History {items}).expect("text archive") }))
}
