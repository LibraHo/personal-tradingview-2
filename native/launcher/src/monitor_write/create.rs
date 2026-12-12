//! V1 group and single-symbol requests use different canonical encodings.
//! Keep request receipts, the frozen plan and any activation notices atomic.
use super::{bind, encode, now, raw, reject, Encoding, Fields, Outcome};
use nas_market_storage::{
    monitor_notice,
    monitor_schedule::{normalize_schedule, normalize_windows},
};
use nas_market_trading::{request_id, sha256_hex, uuid_hex};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{value::RawValue, Value};
type Result<T> = std::result::Result<T, Outcome>;

fn encoded(value: impl serde::Serialize, mode: Encoding) -> Result<String> {
    let mut out = String::new();
    encode(&raw(value), &mut out, 0, mode).ok_or(Outcome::Unsupported)?;
    Ok(out)
}
fn uid() -> Result<String> {
    uuid_hex().map_err(|_| Outcome::Failed)
}

// Stock receipts preserve the caller's field order inside each window,
// but sort windows by start and always put CN before US.
fn windows(input: &Fields, normalized: &Value) -> Result<Box<RawValue>> {
    let mut output = Fields::new();
    if !normalized.as_object().is_some_and(|m| m.is_empty()) {
        let map: Fields = serde_json::from_str(input["session_windows"].get())
            .map_err(|_| Outcome::Unsupported)?;
        for market in ["CN", "US"] {
            if let Some(rows) = map.get(market) {
                let mut rows: Vec<Box<RawValue>> =
                    serde_json::from_str(rows.get()).map_err(|_| Outcome::Unsupported)?;
                rows.sort_by_cached_key(|v| {
                    serde_json::from_str::<Value>(v.get())
                        .ok()
                        .and_then(|r| r["start"].as_str().map(str::to_owned))
                });
                output.insert(market.into(), raw(rows));
            }
        }
    }
    Ok(raw(output))
}

// Pydantic emits these model fields in declaration order. This matters for
// stock watches, whose legacy SHA-256 input is not sorted recursively.
fn ordered(value: &Value, keys: &[&str]) -> Box<RawValue> {
    if value.is_null() {
        return raw(());
    }
    let fields: Fields = keys
        .iter()
        .filter_map(|&key| Some((key.into(), raw(value.get(key)?))))
        .collect();
    raw(fields)
}
fn receipt(
    fields: &Fields,
    body: &Value,
    stock: bool,
    windows: &RawValue,
    schedule: &Value,
) -> Result<Option<(String, String)>> {
    let Some(key) = body["request_id"].as_str() else {
        return Ok(None);
    };
    let ids = if body["push_channel_ids"].is_null() {
        None
    } else {
        let mut ids: Vec<String> = serde_json::from_value(body["push_channel_ids"].clone())
            .map_err(|_| Outcome::Unsupported)?;
        ids.sort();
        ids.dedup();
        Some(raw(ids))
    };
    let always = body["validity"]["mode"] == "always";
    let (prefix, bytes) = if stock {
        let mut parts = vec![
            fields["plan"].clone(),
            fields["event_mode"].clone(),
            fields["interval_seconds"].clone(),
        ];
        if let Some(ids) = ids {
            parts.push(ids)
        }
        if windows.get() != "{}" || !schedule.is_null() {
            let extra = Fields::from([
                ("session_windows".into(), windows.to_owned()),
                (
                    "schedule".into(),
                    ordered(schedule, &["kind", "times", "weekdays", "timezone"]),
                ),
            ]);
            parts.push(raw(extra));
        }
        if !always {
            parts.push(ordered(&body["validity"], &["mode", "expires_at"]))
        }
        ("stock-watch", encoded(parts, Encoding::Workspace)?)
    } else {
        let mut group = fields.clone();
        group.shift_remove("request_id");
        if always {
            group.shift_remove("validity");
        }
        if let Some(ids) = ids {
            group.insert("push_channel_ids".into(), ids);
        }
        ("group-monitor", encoded(group, Encoding::Fingerprint)?)
    };
    Ok(Some((
        request_id(prefix, key),
        sha256_hex(bytes.as_bytes()),
    )))
}

fn existing(tx: &Connection, id: &str, digest: &str, stock: bool) -> Result<bool> {
    let deleted: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scan_deleted_monitors WHERE id=?)",
        [id],
        |r| r.get(0),
    )?;
    if deleted {
        return Err(reject(
            409,
            if stock {
                "此请求创建的盯盘任务已删除，请重新新增监控"
            } else {
                "此请求创建的监控已删除，请重新新增监控"
            },
        ));
    }
    let saved: Option<Option<String>> = tx
        .query_row(
            "SELECT json_extract(payload,'$.request_digest') FROM scan_monitors WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    match saved {
        None => Ok(false),
        Some(found) if found.as_deref() == Some(digest) => Ok(true),
        _ => Err(reject(
            409,
            if stock {
                "此请求已用于另一组盯盘条件"
            } else {
                "此请求已用于另一组监控配置"
            },
        )),
    }
}

fn notices(tx: &Connection, id: &str, monitor: &Fields, body: &Value) -> Result<usize> {
    let recipients = bind(tx, id, &body["push_channel_ids"])?;
    if recipients.is_empty() || monitor["enabled"].get() != "true" {
        return Ok(0);
    }
    let data: Value = serde_json::from_str(raw(monitor).get()).map_err(|_| Outcome::Unsupported)?;
    let notice = monitor_notice::message(&data).ok_or(Outcome::Unsupported)?;
    let payload = encoded(notice, Encoding::Workspace)?;
    for channel in &recipients {
        let stamp = now();
        tx.execute("INSERT OR IGNORE INTO notification_outbox(id,channel_id,event_id,message,status,created,updated)
             VALUES(?,?,?,?,'pending',?,?)",params![uid()?,channel,format!("started:{id}"),payload,stamp,stamp])?;
    }
    Ok(recipients.len())
}

pub(super) fn insert(db: &mut Connection, bytes: &[u8], stock: bool) -> Result<String> {
    let fields = crate::monitor_input::create(bytes, stock).ok_or(Outcome::Unsupported)?;
    let body: Value = serde_json::from_str(raw(&fields).get()).map_err(|_| Outcome::Unsupported)?;
    let schedule = normalize_schedule(&body["schedule"]).ok_or(Outcome::Unsupported)?;
    let normalized = normalize_windows(&body["session_windows"]).ok_or(Outcome::Unsupported)?;
    let windows = windows(&fields, &normalized)?;
    let receipt = receipt(&fields, &body, stock, &windows, &schedule)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = if let Some((id, digest)) = &receipt {
        if existing(&tx, id, digest, stock)? {
            return Ok(id.clone());
        }
        id.clone()
    } else {
        uid()?
    };
    let created = now();
    let plan: Fields = if stock {
        let mut plan: Fields =
            serde_json::from_str(fields["plan"].get()).map_err(|_| Outcome::Unsupported)?;
        plan.insert("id".into(), raw(uid()?));
        plan.insert("version".into(), raw(1));
        plan.insert("updated".into(), raw(created));
        plan
    } else {
        let plan_id = body["plan_id"].as_str().ok_or(Outcome::Unsupported)?;
        let saved: String = tx
            .query_row(
                "SELECT payload FROM scan_plans WHERE id=?",
                [plan_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| reject(404, "记录不存在"))?;
        serde_json::from_str(&saved).map_err(|_| Outcome::Unsupported)?
    };
    if !matches!(body["event_mode"].as_str(), Some("on_enter" | "each_bar")) {
        return Err(reject(422, "事件模式无效"));
    }
    let activated = now();
    if body["validity"]["expires_at"]
        .as_f64()
        .is_some_and(|end| end <= activated)
    {
        return Err(reject(422, "截止时间须晚于当前时间"));
    }
    let name = if stock {
        raw(format!(
            "{} · {}",
            body["symbol"].as_str().ok_or(Outcome::Unsupported)?,
            body["plan"]["name"].as_str().ok_or(Outcome::Unsupported)?
        ))
    } else {
        fields["name"].clone()
    };
    let updated = if stock { created } else { now() };
    let mut monitor = Fields::from([
        ("event_mode".into(), fields["event_mode"].clone()),
        ("id".into(), raw(&id)),
        (
            "plan_id".into(),
            plan.get("id").ok_or(Outcome::Unsupported)?.clone(),
        ),
        (
            "plan_version".into(),
            plan.get("version").ok_or(Outcome::Unsupported)?.clone(),
        ),
        ("plan".into(), raw(&plan)),
        ("name".into(), name),
        (
            "interval_seconds".into(),
            fields["interval_seconds"].clone(),
        ),
        (
            "follow_watchlists".into(),
            raw(!stock && body["follow_watchlists"] == true),
        ),
        ("backfill".into(), raw(body["backfill"] == true)),
        ("session_windows".into(), windows),
        (
            "schedule".into(),
            ordered(&schedule, &["kind", "times", "weekdays", "timezone"]),
        ),
        (
            "trading_only".into(),
            raw(stock || body["trading_only"] == true),
        ),
        ("enabled".into(), raw(stock || body["enabled"] == true)),
        ("activated_at".into(), raw(activated)),
        ("next_run".into(), raw(0)),
        (
            "validity".into(),
            ordered(&body["validity"], &["mode", "expires_at"]),
        ),
    ]);
    if let Some((_, digest)) = receipt {
        monitor.insert("request_digest".into(), raw(digest));
    }
    monitor.insert("updated".into(), raw(updated));
    if !body["push_channel_ids"].is_null() {
        let count = notices(&tx, &id, &monitor, &body)?;
        monitor.insert("start_notice_channels".into(), raw(count));
    }
    if stock {
        let plan_id: String =
            serde_json::from_str(plan["id"].get()).map_err(|_| Outcome::Unsupported)?;
        tx.execute(
            "INSERT INTO scan_plans VALUES(?,1,?,?)",
            params![plan_id, encoded(plan, Encoding::Workspace)?, updated],
        )?;
    }
    tx.execute(
        "INSERT INTO scan_monitors VALUES(?,?,?)",
        params![id, encoded(monitor, Encoding::Workspace)?, updated],
    )?;
    tx.commit()?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor_read::tests::fixture;
    #[test]
    fn stock_retry_matches_the_persisted_request_even_with_a_schedule() {
        let mut db = fixture();
        let request=br#"{
          "request_id":"dddddddddddddddddddddddddddddddd","symbol":"US.AAPL",
          "plan":{"name":"fixture","rules":[{"left":{"name":"PRICE","line":"close"},"op":"gt","right":{"name":"NUMBER","value":10}}]},
          "validity":{"expires_at":1987654321,"mode":"until"},
          "schedule":{"times":["15:30","10:00"],"kind":"daily","timezone":"America/New_York"},
          "session_windows":{"US":[{"end":"16:00","start":"09:30"},{"start":"20:00","end":"03:00"}]},
          "push_channel_ids":[]
        }"#;
        // A receipt generated by the compatibility worker. Retries after its
        // expiry still resolve the old id and must not create a second plan.
        let id = "c3e2cf6f5d60595eafc3017985cee340";
        let saved = r#"{"request_digest":"cc80c6d32480d5735193b8a03a7bfd1de242161108f88994f9d121c243c2040e"}"#;
        db.execute(
            "INSERT INTO scan_monitors VALUES(?,?,1)",
            params![id, saved],
        )
        .unwrap();
        assert_eq!(insert(&mut db, request, true).ok().unwrap(), id);
        assert_eq!(
            db.query_row("SELECT count(*) FROM scan_plans", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn group_retries_only_enqueue_one_activation() {
        let mut db = fixture();
        db.execute(r#"INSERT INTO scan_plans VALUES('p',1,'{"id":"p","version":1,"periods":["1d"],"scope":{"market":"US"}}',1)"#,[]).unwrap();
        let request=br#"{"plan_id":"p","request_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","push_channel_ids":["chat","chat"]}"#;
        let id = insert(&mut db, request, false).ok().unwrap();
        assert_eq!(insert(&mut db, request, false).ok().unwrap(), id);
        let (count, message): (i64, String) = db
            .query_row(
                "SELECT count(*),message FROM notification_outbox",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert!(message.contains("美股") && message.contains("周期：1d"));
    }
}
