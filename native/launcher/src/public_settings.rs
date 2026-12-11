//! HTTP projections for the public SQLite settings shared by the chart and scanner.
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
    let drawings_only = match boolean
        .as_deref()
        .unwrap_or("false")
        .to_ascii_lowercase()
        .as_str()
    {
        "false" | "0" | "off" | "f" | "n" | "no" => false,
        "true" | "1" | "on" | "t" | "y" | "yes" => true,
        _ => return None,
    };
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

// CPython's compact JSON encoder uses shortest round-trip digits and switches
// to signed scientific notation below 1e-4 and at 1e16.
fn float(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let mut buffer = ryu::Buffer::new();
    let shortest = buffer.format_finite(value);
    if let Some((mantissa, exponent)) = shortest.split_once('e') {
        let exp = exponent.parse::<i32>().ok()?;
        return Some(format!("{mantissa}e{exp:+03}"));
    }
    // Ryu also uses fixed notation for the -5 decade. Reuse its digits.
    if let Some(digits) = shortest.trim_start_matches('-').strip_prefix("0.0000") {
        let (first, tail) = digits.split_at(1);
        let sign = if value.is_sign_negative() { "-" } else { "" };
        let dot = if tail.is_empty() { "" } else { "." };
        return Some(format!("{sign}{first}{dot}{tail}e-05"));
    }
    Some(shortest.to_owned())
}

#[derive(Clone, Copy, PartialEq)]
enum Encoding {
    SettingResponse,
    ThemeResponse,
    Database,
}

fn string(out: &mut String, value: &str, mode: Encoding) -> Option<()> {
    use std::fmt::Write;
    let quoted = serde_json::to_string(value).ok()?;
    if mode != Encoding::Database {
        out.push_str(&quoted);
    } else {
        // json.dumps defaults to ensure_ascii=True for these persistent settings.
        for c in quoted.chars() {
            if c < '\u{7f}' {
                out.push(c);
            } else {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{unit:04x}").ok()?;
                }
            }
        }
    }
    Some(())
}

/// Raw numeric tokens preserve legacy integers larger than u64. IndexMap gives
/// duplicate object names their last value at their first insertion position.
fn encode(raw: &RawValue, out: &mut String, depth: usize, mode: Encoding) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    let text = raw.get();
    match text.as_bytes().first()? {
        b'{' => {
            let entries: IndexMap<String, &RawValue> = serde_json::from_str(text).ok()?;
            out.push('{');
            for (i, (k, v)) in entries
                .iter()
                .filter(|(k, _)| mode != Encoding::SettingResponse || !k.starts_with("_sa"))
                .enumerate()
            {
                if i != 0 {
                    out.push_str(if mode == Encoding::Database {
                        ", "
                    } else {
                        ","
                    });
                }
                string(out, k, mode)?;
                out.push_str(if mode == Encoding::Database {
                    ": "
                } else {
                    ":"
                });
                encode(v, out, depth + 1, mode)?;
            }
            out.push('}');
        }
        b'[' => {
            let values: Vec<&RawValue> = serde_json::from_str(text).ok()?;
            out.push('[');
            for (i, v) in values.iter().enumerate() {
                if i != 0 {
                    out.push_str(if mode == Encoding::Database {
                        ", "
                    } else {
                        ","
                    });
                }
                encode(v, out, depth + 1, mode)?;
            }
            out.push(']');
        }
        b'"' => string(out, &serde_json::from_str::<String>(text).ok()?, mode)?,
        b't' | b'f' | b'n' => out.push_str(text),
        _ if text.contains(['.', 'e', 'E']) => out.push_str(&float(text.parse().ok()?)?),
        _ if text.trim_start_matches('-').len() > 4300 => return None,
        _ => out.push_str(if text == "-0" { "0" } else { text }),
    }
    Some(())
}

fn stored(cell: Value, filter_private: bool) -> Option<String> {
    let bytes = match cell {
        Value::Text(s) => s.into_bytes(),
        Value::Blob(data) => data,
        _ => return None,
    };
    // The reference decoder also supports non-UTF-8 blobs. Delegate those.
    let raw: &RawValue = serde_json::from_slice(&bytes).ok()?;
    let mut out = String::with_capacity(bytes.len());
    encode(
        raw,
        &mut out,
        0,
        if filter_private {
            Encoding::SettingResponse
        } else {
            Encoding::ThemeResponse
        },
    )?;
    Some(out)
}

fn revision(cell: Option<Value>) -> Option<String> {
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
            return (rev == query.since.to_string())
                .then(|| format!(r#"{{"drawing_revision":{rev},"changed":false}}"#));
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

pub struct Reply {
    pub code: u16,
    pub json: String,
}

impl Reply {
    fn detail(code: u16, message: &str) -> Self {
        Self {
            code,
            json: serde_json::json!({"detail":message}).to_string(),
        }
    }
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
        if revision.get() != "null" && revision.get().parse::<i64>().is_err() {
            return None;
        }
    }
    let value = fields.get("value")?;
    let payload = match kind {
        Key::Workspace => return None,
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
