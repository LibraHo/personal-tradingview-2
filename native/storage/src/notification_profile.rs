//! Delivery profile rules shared by the HTTP gateway and embedded workers.
//! Credentials and public responses are serialized independently.
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

pub const FETCH: &str = "SELECT secret,payload,cursor FROM notification_channels WHERE id=?";
pub const MISSING: &str =
    "SELECT EXISTS(SELECT value FROM json_each(?) EXCEPT SELECT id FROM scan_monitors)";
pub const LATEST: &str = "SELECT COALESCE(MAX(cursor),0) FROM scan_events";
pub const UPDATE: &str = "UPDATE notification_channels SET payload=?,secret=?,cursor=? WHERE id=?";
pub const INSERT: &str =
    "INSERT INTO notification_channels(id,payload,secret,cursor) VALUES(?,?,?,?)";
pub const CANCEL:&str="UPDATE notification_outbox SET status='cancelled',updated=? WHERE channel_id=? AND status IN ('pending','retry')";
pub const BACKLOG:&str="SELECT e.cursor,e.payload,r.bindings FROM scan_events e LEFT JOIN monitor_push_routes r ON r.monitor_id=e.monitor_id WHERE e.cursor>? AND e.cursor<=? ORDER BY e.cursor";
pub const UNAVAILABLE: &str = "所选监控已不存在，请重新读取";
pub const INVALID: &str = "通知配置无效";

type Fields = IndexMap<String, String>;

// Optional routing fields preserve the existing task bindings on update.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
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

fn field_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .next()
            .is_some_and(|c| c == b'_' || c.is_ascii_alphabetic())
        && s.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
}

pub fn parse(bytes: &[u8]) -> Option<Input> {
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

pub struct Edit {
    pub payload: String,
    pub credentials: String,
    pub response: String,
    pub check_monitors: Option<String>,
    pub changed: bool,
    pub expanded: bool,
}
impl Edit {
    pub fn cancel_pending(&self) -> bool {
        self.changed && !self.expanded
    }
}

pub fn prepare(
    input: Input,
    ident: &str,
    previous: Option<(&str, &str)>,
    validate_url: impl FnOnce(&str) -> Result<(), &'static str>,
) -> Result<Edit, &'static str> {
    let name = input
        .name
        .trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
        .to_owned();
    if name.is_empty() {
        return Err("通知配置无效");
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
        return Err("请求格式、消息字段或成功条件无效");
    }

    let (old_secret, old): (Secret, Previous) = match previous {
        Some((secret, payload)) => (
            serde_json::from_str(secret).map_err(|_| INVALID)?,
            serde_json::from_str(payload).map_err(|_| INVALID)?,
        ),
        None => (
            Secret::default(),
            Previous {
                confirmation: "confirmed".into(),
                ..Default::default()
            },
        ),
    };
    let url = input
        .url
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| old_secret.url.clone());
    validate_url(&url)?;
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
        return Err("请求头格式无效");
    }
    if !explicit_headers
        && !headers.is_empty()
        && !old_secret.url.is_empty()
        && old_secret.url != url
    {
        return Err("修改地址时请重新填写请求头，或填 {} 清空");
    }
    let check_monitors = input
        .monitor_ids
        .as_ref()
        .filter(|ids| !ids.is_empty())
        .map(|ids| serde_json::to_string(ids).expect("string list is JSON"));
    let mut monitors = input.monitor_ids.unwrap_or_else(|| old.monitor_ids.clone());
    let mut seen = std::collections::HashSet::new();
    monitors.retain(|s| seen.insert(s.clone()));
    let all_monitors = input.all_monitors.unwrap_or(old.all_monitors);
    let confirmation = input
        .confirmation
        .unwrap_or_else(|| old.confirmation.clone());
    let changed = previous.is_some()
        && (old.enabled != input.enabled
            || monitors != old.monitor_ids
            || confirmation != old.confirmation
            || all_monitors != old.all_monitors);
    let expanded = changed
        && old.enabled
        && input.enabled
        && (confirmation == "all" || confirmation == old.confirmation)
        && (all_monitors || !old.all_monitors && old.monitor_ids.iter().all(|s| seen.contains(s)));
    let value = Config {
        id: ident.to_owned(),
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
    let revision = old
        .routing_revision
        .checked_add(i64::from(changed && !expanded))
        .ok_or(INVALID)?;
    let secret = Secret { url, headers };
    let payload = serde_json::to_string(&Stored {
        value: &value,
        routing_revision: revision,
    })
    .map_err(|_| INVALID)?;
    let credentials = serde_json::to_string(&secret).map_err(|_| INVALID)?;
    let response = serde_json::to_string(&Public {
        value: &value,
        has_url: true,
        has_headers: !secret.headers.is_empty(),
    })
    .expect("public config is JSON");
    Ok(Edit {
        payload,
        credentials,
        response,
        check_monitors,
        changed,
        expanded,
    })
}

pub const DELETE: &str = "DELETE FROM notification_channels WHERE id=?";
pub const EXISTS: &str = "SELECT EXISTS(SELECT 1 FROM notification_channels WHERE id=?)";
pub const RECENT_TEST:&str="SELECT EXISTS(SELECT 1 FROM notification_outbox WHERE channel_id=? AND event_id LIKE 'test:%' AND (created>? OR status IN ('pending','retry','sending')))";
pub const TEST_DELAY: f64 = 30.;
pub const TEST_WAIT: &str = "测试已排队或刚刚发送，请稍后查看记录";
pub const TEST_MESSAGE: &str = r#"{"title": "NAS Market · 通知测试", "body": "这是你在 NAS Market 设置页发起的测试消息。收到后即可启用所选监控的通知。"}"#;
pub const RECORDS:&str="SELECT id,channel_id,event_id,status,attempts,created,updated,error FROM notification_outbox ORDER BY created DESC LIMIT 100";
