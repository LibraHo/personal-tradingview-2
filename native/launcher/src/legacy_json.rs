//! Read and write the V1 JSON wire and SQLite representations.
use indexmap::IndexMap;
use rusqlite::types::Value;
use serde_json::value::RawValue;

// CPython's compact JSON encoder uses shortest round-trip digits and switches
// to signed scientific notation below 1e-4 and at 1e16.
pub(crate) fn float(value: f64) -> Option<String> {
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
pub(crate) enum Encoding {
    SettingResponse,
    ThemeResponse,
    Compact,
    Database,
    Workspace,
    Fingerprint,
}

pub(crate) fn string(out: &mut String, value: &str, mode: Encoding) -> Option<()> {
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
pub(crate) fn encode(raw: &RawValue, out: &mut String, depth: usize, mode: Encoding) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    let text = raw.get();
    match text.as_bytes().first()? {
        b'{' => {
            let mut entries: IndexMap<String, &RawValue> = serde_json::from_str(text).ok()?;
            if mode == Encoding::Fingerprint { entries.sort_keys(); }
            out.push('{');
            for (i, (k, v)) in entries
                .iter()
                .filter(|(k, _)| mode != Encoding::SettingResponse || !k.starts_with("_sa"))
                .enumerate()
            {
                if i != 0 {
                    out.push_str(
                        if matches!(mode, Encoding::Database | Encoding::Workspace | Encoding::Fingerprint) {
                            ", "
                        } else {
                            ","
                        },
                    );
                }
                string(out, k, mode)?;
                out.push_str(
                    if matches!(mode, Encoding::Database | Encoding::Workspace | Encoding::Fingerprint) {
                        ": "
                    } else {
                        ":"
                    },
                );
                encode(v, out, depth + 1, mode)?;
            }
            out.push('}');
        }
        b'[' => {
            let values: Vec<&RawValue> = serde_json::from_str(text).ok()?;
            out.push('[');
            for (i, v) in values.iter().enumerate() {
                if i != 0 {
                    out.push_str(
                        if matches!(mode, Encoding::Database | Encoding::Workspace | Encoding::Fingerprint) {
                            ", "
                        } else {
                            ","
                        },
                    );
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

pub(crate) fn json_bytes(cell: Value) -> Option<Vec<u8>> {
    match cell {
        Value::Text(s) => Some(s.into_bytes()),
        Value::Blob(bytes) => Some(bytes),
        _ => None,
    }
}

pub(crate) fn stored(cell: Value, filter_private: bool) -> Option<String> {
    let bytes = json_bytes(cell)?;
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
