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

fn string(out: &mut String, value: &str) -> Option<()> {
    out.push_str(&serde_json::to_string(value).ok()?);
    Some(())
}

/// Raw numeric tokens preserve legacy integers larger than u64. IndexMap gives
/// duplicate object names their last value at their first insertion position.
fn encode(raw: &RawValue, out: &mut String, depth: usize, filter_private: bool) -> Option<()> {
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
                .filter(|(k, _)| !filter_private || !k.starts_with("_sa"))
                .enumerate()
            {
                if i != 0 {
                    out.push(',');
                }
                string(out, k)?;
                out.push(':');
                encode(v, out, depth + 1, filter_private)?;
            }
            out.push('}');
        }
        b'[' => {
            let values: Vec<&RawValue> = serde_json::from_str(text).ok()?;
            out.push('[');
            for (i, v) in values.iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                encode(v, out, depth + 1, filter_private)?;
            }
            out.push(']');
        }
        b'"' => string(out, &serde_json::from_str::<String>(text).ok()?)?,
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
    encode(raw, &mut out, 0, filter_private)?;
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
