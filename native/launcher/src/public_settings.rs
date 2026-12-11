//! HTTP projections for the public SQLite settings shared by the chart and scanner.
use crate::http_reply::Reply;
use crate::legacy_json::{encode, stored, string, Encoding};
use indexmap::IndexMap;
use nas_market_settings::{self as settings, Key};
use rusqlite::types::Value;
use serde_json::value::RawValue;
use std::{env, path::Path};

/// FastAPI accepts several spellings for booleans. Unusual integer spellings and
/// validation errors are sent to the schema validator before any database read.
pub struct Query {
    drawings_only: bool,
    since: i64,
}

pub fn query(raw: &str) -> Option<Query> {
    let mut boolean = None;
    let mut integer = None;
    for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
        match key.as_ref() {
            "drawings_only" => boolean = Some(value),
            "since" => integer = Some(value),
            _ => {}
        }
    }
    let drawings_only = crate::http_reply::boolean(boolean.as_deref().unwrap_or("false"))?;
    let value = integer.as_deref().unwrap_or("-1");
    if value.len() > 19 {
        return None;
    }
    let since = value.parse().ok()?;
    Some(Query {
        drawings_only,
        since,
    })
}

pub(crate) fn revision(cell: Option<Value>) -> Option<String> {
    match cell {
        None => Some("0".into()),
        Some(Value::Integer(i)) => Some(i.to_string()),
        Some(Value::Text(s)) => {
            let value = s.trim_matches(|c: char| c.is_ascii_whitespace());
            let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
            if digits.is_empty()
                || digits.len() > 4300
                || !digits.bytes().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            let digits = digits.trim_start_matches('0');
            if digits.is_empty() {
                return Some("0".into());
            }
            Some(format!(
                "{}{digits}",
                if value.starts_with('-') { "-" } else { "" }
            ))
        }
        _ => None,
    }
}

pub fn read(path: &Path, key: &str, kind: Key, query: Query) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    if kind == Key::Workspace {
        let (workspace, rev) = settings::workspace(path, false, |workspace, rev| {
            Ok::<_, ()>(((workspace, rev), None))
        })
        .ok()?
        .ok()?;
        let rev = revision(rev)?;
        if query.drawings_only {
            if rev == query.since.to_string() {
                return Some(format!(r#"{{"drawing_revision":{rev},"changed":false}}"#));
            }
            let raw = crate::drawing_workspace::decode(workspace)?;
            let view = crate::drawing_workspace::encoded(
                &crate::drawing_workspace::view(&raw),
                Encoding::SettingResponse,
            )?;
            return Some(format!(
                r#"{{"drawing_revision":{rev},"changed":true,"value":{view}}}"#
            ));
        }
        let workspace = match workspace {
            Some(cell) => stored(cell, true)?,
            None => {
                let config = env::var("DEFAULT_SYMBOLS")
                    .unwrap_or_else(|_| "US.SNDK,US.SNXX,US.SNDQ".into());
                let symbols = serde_json::to_string(&config.split(',').collect::<Vec<_>>()).ok()?;
                format!(r#"{{"symbols":{symbols},"layout":1}}"#)
            }
        };
        return Some(format!(
            r#"{{"value":{workspace},"drawing_revision":{rev}}}"#
        ));
    }
    let value = match settings::read(path, key).ok()? {
        None => {
            if kind == Key::Theme {
                "null".into()
            } else {
                "{}".into()
            }
        }
        Some(cell) => stored(cell, kind != Key::Theme)?,
    };
    Some(format!(r#"{{"value":{value}}}"#))
}

fn initialize(raw: Option<&&RawValue>) -> Option<bool> {
    let Some(raw) = raw else {
        return Some(false);
    };
    match raw.get() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        value if value.starts_with('"') => match serde_json::from_str::<String>(value)
            .ok()?
            .to_ascii_lowercase()
            .as_str()
        {
            "true" | "1" | "t" | "on" | "y" | "yes" => Some(true),
            "false" | "0" | "f" | "off" | "n" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

enum Payload {
    Save(String),
    Reject(Reply),
}

fn depth(value: &RawValue) -> Option<Payload> {
    let invalid = |detail| Some(Payload::Reject(Reply::detail(400, detail)));
    let Ok(fields) = serde_json::from_str::<IndexMap<String, &RawValue>>(value.get()) else {
        return invalid("盘口设置格式不正确");
    };
    let field = |name: &str| fields.get(name).map(|v| v.get());
    for key in ["enabled", "cached"] {
        if !matches!(field(key), Some("true" | "false")) {
            return invalid("盘口设置格式不正确");
        }
    }
    for key in ["amount", "qty"] {
        let Some(n) = field(key).and_then(|text| text.parse::<f64>().ok()) else {
            return invalid("盘口金额和股数须为有效非负数");
        };
        if !n.is_finite() {
            return None;
        }
        if !(0.0..=1e12).contains(&n) {
            return invalid("盘口金额和股数须为有效非负数");
        }
    }
    let count = field("count").unwrap_or("null");
    if count.starts_with(['{', '[']) {
        return None;
    }
    if !count
        .parse::<f64>()
        .ok()
        .is_some_and(|n| [1., 2., 3., 5., 8.].contains(&n))
    {
        return invalid("盘口每边条数不正确");
    }
    let mut payload = String::from("{");
    for (index, key) in ["enabled", "cached", "amount", "qty", "count"]
        .iter()
        .enumerate()
    {
        if index > 0 {
            payload.push_str(", ");
        }
        string(&mut payload, key, Encoding::Database)?;
        payload.push_str(": ");
        encode(fields.get(*key)?, &mut payload, 0, Encoding::Database)?;
    }
    payload.push('}');
    Some(Payload::Save(payload))
}

/// None means validation needs the ASGI schema or a retained legacy decoder.
/// In that case no write has been committed. A SQLite error never retries the write.
pub fn put(
    path: &Path,
    key: &str,
    kind: Key,
    body: &[u8],
) -> Option<Result<Reply, rusqlite::Error>> {
    if !path.is_file() {
        return None;
    }
    let fields: IndexMap<String, &RawValue> = serde_json::from_slice(body).ok()?;
    let init = initialize(fields.get("initialize"))?;
    if let Some(revision) = fields.get("drawing_revision") {
        let digits = revision.get().trim_start_matches('-');
        if revision.get() != "null"
            && (digits.len() > 4300 || !digits.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
    }
    let value = fields.get("value")?;
    let payload = match kind {
        Key::Workspace => {
            return crate::drawing_workspace::save(
                path,
                value,
                fields.get("drawing_revision").map(|x| x.get()),
            )
        }
        Key::Theme => {
            let Ok(theme) = serde_json::from_str::<String>(value.get()) else {
                return Some(Ok(Reply::detail(422, "主题须为 dark 或 light")));
            };
            if !matches!(theme.as_str(), "dark" | "light") {
                return Some(Ok(Reply::detail(422, "主题须为 dark 或 light")));
            }
            serde_json::to_string(&theme).ok()?
        }
        Key::Depth => match depth(value)? {
            Payload::Save(encoded) => encoded,
            Payload::Reject(reply) => return Some(Ok(reply)),
        },
        Key::Templates => {
            let mut out = String::new();
            encode(value, &mut out, 0, Encoding::Database)?;
            out
        }
    };
    if payload.len() > 100_000 {
        return Some(Ok(Reply::detail(413, "设置过大")));
    }
    let result =
        settings::save_projected(path, key, &payload, init && kind == Key::Theme, |winner| {
            let json = if kind == Key::Theme {
                let value = stored(winner.ok_or(())?, true).ok_or(())?;
                format!(r#"{{"value":{value}}}"#)
            } else {
                r#"{"ok":true}"#.into()
            };
            Ok(Reply { code: 200, json })
        });
    match result {
        Ok(Ok(reply)) => Some(Ok(reply)),
        Ok(Err(())) => None,
        Err(error) => Some(Err(error)),
    }
}
