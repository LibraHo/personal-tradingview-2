//! Canonical monitor requests. Preserve nested object order for stock-watch
//! receipts, and leave non-canonical inputs to the original validation adapter.
use indexmap::IndexMap;
use serde_json::{
    value::{to_raw_value, RawValue},
    Value,
};

type Object = IndexMap<String, Box<RawValue>>;

const DEFAULTS: &str = r#"{
    "validity":{"mode":"always"},"session_windows":null,"push_channel_ids":null,
    "plan_id":null,"name":"后台监控","interval_seconds":120,"follow_watchlists":true,
    "backfill":false,"trading_only":true,"enabled":true,"event_mode":"on_enter","schedule":null
}"#;
const STOCK_DEFAULTS: &str = r#"{
    "validity":{"mode":"always"},"session_windows":null,"schedule":null,"push_channel_ids":null,
    "request_id":null,"symbol":null,"plan":null,"interval_seconds":120,"event_mode":"on_enter"
}"#;

fn valid(key: &str, v: &Value) -> bool {
    match key {
        "validity" => v
            .as_object()
            .is_some_and(|fields| match v["mode"].as_str() {
                Some("always" | "once") => fields.len() == 1,
                Some("until") => {
                    fields.len() == 2
                        && v["expires_at"]
                            .as_i64()
                            .is_some_and(|n| (1..=253402271999).contains(&n))
                }
                _ => false,
            }),
        "session_windows" | "schedule" => v.is_null() || v.is_object(),
        "push_channel_ids" => {
            v.is_null()
                || v.as_array()
                    .is_some_and(|ids| ids.len() <= 100 && ids.iter().all(Value::is_string))
        }
        "interval_seconds" => v.as_u64().is_some_and(|n| (30..=86400).contains(&n)),
        "follow_watchlists" | "backfill" | "trading_only" | "enabled" => v.is_boolean(),
        "name" | "plan_id" | "event_mode" => v.is_string(),
        "symbol" => v
            .as_str()
            .is_some_and(|s| (4..=32).contains(&s.chars().count())),
        "plan" => v.is_object(),
        "request_id" => {
            v.is_null()
                || v.as_str().is_some_and(|s| {
                    s.len() == 32
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
        }
        _ => false,
    }
}

pub fn create(body: &[u8], stock: bool) -> Option<Vec<u8>> {
    let mut input: Object = serde_json::from_slice(body).ok()?;
    let mut fields: Object =
        serde_json::from_str(if stock { STOCK_DEFAULTS } else { DEFAULTS }).ok()?;
    if !stock {
        fields.insert("request_id".into(), to_raw_value(&()).ok()?);
    }
    for (key, field) in fields.iter_mut() {
        if let Some(value) = input.shift_remove(key) {
            *field = value
        }
        let value: Value = serde_json::from_str(field.get()).ok()?;
        if !valid(key, &value) {
            return None;
        }
        if stock {
            match key.as_str() {
                "request_id" if value.is_null() => return None,
                "event_mode" if !matches!(value.as_str(), Some("on_enter" | "each_bar")) => {
                    return None
                }
                "plan" => *field = crate::scanner_plans::watch_plan(field)?,
                _ => {}
            }
        }
    }
    let method = if stock { "stock" } else { "create" };
    serde_json::to_vec(&(method, (fields,))).ok()
}

/// Validate the merged shape like the browser model, but send only supplied
/// keys. The worker reloads the row under the write lock and applies the patch.
pub fn edit(id: &str, body: &[u8], stored: &str) -> Option<Vec<u8>> {
    let patch: Object = serde_json::from_slice(body).ok()?;
    let previous: Value = serde_json::from_str(stored).ok()?;
    let defaults: Value = serde_json::from_str(DEFAULTS).ok()?;
    let fields = defaults.as_object()?;
    if !previous.is_object() || patch.keys().any(|k| !fields.contains_key(k)) {
        return None;
    }
    for (key, default) in fields {
        if let Some(v) = patch.get(key) {
            if !valid(key, &serde_json::from_str(v.get()).ok()?) {
                return None;
            }
        } else if !valid(key, previous.get(key).unwrap_or(default)) {
            return None;
        }
    }
    serde_json::to_vec(&("edit", (id, patch))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_do_not_send_unspecified_fields() {
        let prior = r#"{"plan_id":"p","enabled":true,"name":"updated by another client"}"#;
        let request = edit("m", br#"{"enabled":false}"#, prior).unwrap();
        let decoded: Value = serde_json::from_slice(&request).unwrap();
        assert_eq!(decoded, serde_json::json!(["edit",["m",{"enabled":false}]]));
        assert!(edit("m", br#"{"interval_seconds":29}"#, prior).is_none());
        assert!(edit("m", br#"{"request_id":"invalid"}"#, prior).is_none());
    }
}
