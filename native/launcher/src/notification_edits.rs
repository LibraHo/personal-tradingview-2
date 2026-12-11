//! Configure an operator's notification destination in one SQLite transaction.
use crate::{
    http_reply::Reply,
    legacy_json::{self, Encoding},
};
use indexmap::IndexMap;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

type Fields = IndexMap<String, String>;

// Optional routing fields preserve the existing task bindings on update.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    name: String,
    #[serde(default)]
    enabled: bool,
    url: Option<String>,
    headers: Option<Fields>,
    monitor_ids: Option<Vec<String>>,
    all_monitors: Option<bool>,
    confirmation: Option<String>,
    daily_limit: Option<i64>,
    format: Option<String>,
    title_field: Option<String>,
    body_field: Option<String>,
    success_field: Option<String>,
    success_value: Option<String>,
    extra_fields: Option<Fields>,
}

#[derive(Serialize, Deserialize, Default)]
struct Secret {
    url: String,
    headers: Fields,
}

#[derive(Serialize)]
struct Config {
    id: String,
    name: String,
    enabled: bool,
    monitor_ids: Vec<String>,
    all_monitors: bool,
    confirmation: String,
    daily_limit: i64,
    format: String,
    title_field: String,
    body_field: String,
    success_field: String,
    success_value: String,
    extra_fields: Fields,
}

#[derive(Deserialize, Default)]
struct Previous {
    enabled: bool,
    monitor_ids: Vec<String>,
    #[serde(default)]
    all_monitors: bool,
    confirmation: String,
    #[serde(default)]
    routing_revision: i64,
}

fn database_json(v: &impl Serialize) -> Option<String> {
    let raw = serde_json::value::to_raw_value(v).ok()?;
    let mut json = String::new();
    legacy_json::encode(&raw, &mut json, 0, Encoding::Database)?;
    Some(json)
}
fn field_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .next()
            .is_some_and(|c| c == b'_' || c.is_ascii_alphabetic())
        && s.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
}

pub(super) fn parse(bytes: &[u8]) -> Option<Input> {
    let fields: IndexMap<String, &serde_json::value::RawValue> =
        serde_json::from_slice(bytes).ok()?;
    if fields
        .iter()
        .any(|(k, v)| v.get() == "null" && !matches!(k.as_str(), "url" | "headers"))
    {
        return None;
    }
    let input: Input = serde_json::from_slice(bytes).ok()?;
    let size = |s: &Option<String>| s.as_deref().map_or(0, |s| s.chars().count());
    if !(1..=80).contains(&input.name.chars().count())
        || size(&input.url) > 4096
        || size(&input.title_field) > 64
        || size(&input.body_field) > 64
        || size(&input.success_field) > 100
        || size(&input.success_value) > 100
        || !matches!(input.format.as_deref(), None | Some("json" | "form"))
        || !matches!(
            input.confirmation.as_deref(),
            None | Some("confirmed" | "preview" | "all")
        )
        || !matches!(input.daily_limit, None | Some(1..=1000))
        || input.monitor_ids.as_ref().is_some_and(|v| v.len() > 100)
    {
        return None;
    }
    Some(input)
}

fn ordinary_url(url: &str) -> bool {
    // Other URL spellings (including IPv6 literals, userinfo and invalid ports)
    // are checked by the original URL parser before any settings are changed.
    let Some((scheme, tail)) = url.split_once("://") else {
        return false;
    };
    let authority = tail.split(['/', '?']).next().unwrap_or("");
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(h, p)| (h, Some(p)));
    matches!(scheme, "https" | "http")
        && !host.is_empty()
        && host
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'-' | b'.'))
        && port.is_none_or(|p| {
            !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok()
        })
        && url.len() <= 4096
        && url.bytes().all(|c| (33..=126).contains(&c) && c != b'#')
}

pub(super) fn save(
    db: &Connection,
    id: Option<&str>,
    input: Input,
) -> rusqlite::Result<Option<Reply>> {
    let invalid = |message| Ok(Some(Reply::detail(422, message)));
    let name = input
        .name
        .trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
        .to_owned();
    if name.is_empty() {
        return invalid("通知配置无效");
    }
    let title_field = input.title_field.unwrap_or_else(|| "title".into());
    let body_field = input.body_field.unwrap_or_else(|| "body".into());
    let success_field = input.success_field.unwrap_or_default();
    let extra_fields = input.extra_fields.unwrap_or_default();
    if !field_name(&title_field)
        || !field_name(&body_field)
        || title_field == body_field
        || (!success_field.is_empty()
            && success_field.split('.').any(|p| {
                p.is_empty() || !p.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
            }))
        || extra_fields.len() > 20
        || extra_fields
            .iter()
            .any(|(k, v)| k.chars().count() > 64 || v.chars().count() > 2000)
    {
        return invalid("请求格式、消息字段或成功条件无效");
    }

    let (old_secret, old, cursor) = if let Some(id) = id {
        let record = db
            .query_row(
                "SELECT secret,payload,cursor FROM notification_channels WHERE id=?",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((secret, payload, cursor)) = record else {
            return Ok(Some(Reply::detail(404, "通知渠道不存在")));
        };
        let (Ok(secret), Ok(previous)) = (
            serde_json::from_str(&secret),
            serde_json::from_str(&payload),
        ) else {
            return Ok(None);
        };
        (secret, previous, cursor)
    } else {
        (
            Secret::default(),
            Previous {
                confirmation: "confirmed".into(),
                ..Default::default()
            },
            0,
        )
    };
    let url = input
        .url
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| old_secret.url.clone());
    if !ordinary_url(&url) {
        return Ok(None);
    }
    let explicit_headers = input.headers.is_some();
    let headers = input.headers.unwrap_or(old_secret.headers);
    if headers.len() > 20
        || headers.iter().any(|(k, v)| {
            !(1..=80).contains(&k.len())
                || !k.bytes().all(|c| c == b'-' || c.is_ascii_alphanumeric())
                || matches!(
                    k.to_ascii_lowercase().as_str(),
                    "host" | "content-length" | "connection" | "transfer-encoding"
                )
                || v.len() > 4096
                || !v.bytes().all(|c| (32..=126).contains(&c))
        })
    {
        return invalid("请求头格式无效");
    }
    if !explicit_headers
        && !headers.is_empty()
        && !old_secret.url.is_empty()
        && old_secret.url != url
    {
        return invalid("修改地址时请重新填写请求头，或填 {} 清空");
    }
    let mut monitors = if let Some(ids) = input.monitor_ids {
        let missing: bool = !ids.is_empty()
            && db.query_row(
                "SELECT EXISTS(SELECT value FROM json_each(?) EXCEPT SELECT id FROM scan_monitors)",
                [serde_json::to_string(&ids).expect("string list is JSON")],
                |r| r.get(0),
            )?;
        if missing {
            return invalid("所选监控已不存在，请重新读取");
        }
        ids
    } else {
        old.monitor_ids.clone()
    };
    let mut seen = std::collections::HashSet::new();
    monitors.retain(|s| seen.insert(s.clone()));
    let all_monitors = input.all_monitors.unwrap_or(old.all_monitors);
    let confirmation = input
        .confirmation
        .unwrap_or_else(|| old.confirmation.clone());
    let changed = id.is_some()
        && (old.enabled != input.enabled
            || monitors != old.monitor_ids
            || confirmation != old.confirmation
            || all_monitors != old.all_monitors);
    let expanded = changed
        && old.enabled
        && input.enabled
        && (confirmation == "all" || confirmation == old.confirmation)
        && (all_monitors || !old.all_monitors && old.monitor_ids.iter().all(|s| seen.contains(s)));
    let latest: i64 = db.query_row("SELECT COALESCE(MAX(cursor),0) FROM scan_events", [], |r| {
        r.get(0)
    })?;
    if expanded
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM scan_events WHERE cursor>? AND cursor<=?)",
            params![cursor, latest],
            |r| r.get::<_, bool>(0),
        )?
    {
        // Older signals need the legacy message formatter. Roll back before
        // replaying this operation with its original body on the worker.
        return Ok(None);
    }
    let ident = match id {
        Some(id) => id.to_owned(),
        None => nas_market_trading::uuid_hex()
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
    };
    let value = Config {
        id: ident,
        name,
        enabled: input.enabled,
        monitor_ids: monitors,
        all_monitors,
        confirmation,
        daily_limit: input.daily_limit.unwrap_or(100),
        format: input.format.unwrap_or_else(|| "json".into()),
        title_field,
        body_field,
        success_field,
        success_value: input.success_value.unwrap_or_default(),
        extra_fields,
    };
    #[derive(Serialize)]
    struct Stored<'a> {
        #[serde(flatten)]
        value: &'a Config,
        routing_revision: i64,
    }
    #[derive(Serialize)]
    struct Public<'a> {
        #[serde(flatten)]
        value: &'a Config,
        has_url: bool,
        has_headers: bool,
    }
    let Some(revision) = old
        .routing_revision
        .checked_add(i64::from(changed && !expanded))
    else {
        return Ok(None);
    };
    let secret = Secret { url, headers };
    let Some(payload) = database_json(&Stored {
        value: &value,
        routing_revision: revision,
    }) else {
        return Ok(None);
    };
    let Some(credentials) = database_json(&secret) else {
        return Ok(None);
    };
    let response = serde_json::to_string(&Public {
        value: &value,
        has_url: true,
        has_headers: !secret.headers.is_empty(),
    })
    .expect("public config is JSON");
    let Some(json) = legacy_json::stored(rusqlite::types::Value::Text(response), true) else {
        return Ok(None);
    };
    if let Some(id) = id {
        db.execute(
            "UPDATE notification_channels SET payload=?,secret=?,cursor=? WHERE id=?",
            params![
                payload,
                credentials,
                if changed { latest } else { cursor },
                id
            ],
        )?;
        if changed && !expanded {
            db.execute("UPDATE notification_outbox SET status='cancelled',updated=? WHERE channel_id=? AND status IN ('pending','retry')",
                params![crate::trade_http::now(),id])?;
        }
    } else {
        db.execute(
            "INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,?,?)",
            params![value.id, payload, credentials, latest],
        )?;
    }
    Ok(Some(Reply { code: 200, json }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification_routes::Action;

    #[test]
    fn native_channel_change_keeps_credentials_and_rolls_back_rejected_retarget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE scan_events(cursor INTEGER); INSERT INTO scan_events VALUES(3)",
        )
        .unwrap();
        let reply=Action::Save(None).run(&path,br#"{"name":"a","url":"https://fixture.invalid","headers":{"X-Demo":"private-fixture"}}"#)
            .unwrap().unwrap();
        assert_eq!(reply.code, 200);
        assert!(!reply.json.contains("private-fixture"));
        let public: serde_json::Value = serde_json::from_str(&reply.json).unwrap();
        let id = public["id"].as_str().unwrap();
        let read = || {
            db.query_row(
                "SELECT secret,cursor FROM notification_channels WHERE id=?",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
        };
        let before = read();
        assert_eq!(before.1, 3);
        for (body, status) in [
            (br#"{"name":"b"}"#.as_slice(), 200),
            (
                br#"{"name":"b","url":"https://other.invalid"}"#.as_slice(),
                422,
            ),
        ] {
            assert_eq!(
                Action::Save(Some(id.into()))
                    .run(&path, body)
                    .unwrap()
                    .unwrap()
                    .code,
                status
            );
            assert_eq!(read(), before);
        }
    }
}
