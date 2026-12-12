//! Opening-five responses that require no provider I/O. On expiry the worker
//! serializes refreshes and can serve a stale ready range if the provider fails.
use crate::{
    cache_status::revision,
    chart_http::{response, Body},
    legacy_json::{encode, Encoding},
};
use chrono::{Datelike, NaiveDate};
use hyper::{Response, StatusCode};
use indexmap::IndexMap;
use nas_market_storage::{
    monitor_clock::{local, market_zone},
    opening,
    scan_scope::radar_symbol,
};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{value::RawValue, Value};
use std::{collections::HashMap, path::Path, time::Duration};

#[derive(Deserialize)]
pub(super) struct Spec {
    label: String,
    metadata: IndexMap<String, Box<RawValue>>,
}

pub(super) fn read(
    specs: &HashMap<String, Spec>,
    lookback: i64,
    path: &Path,
    args: &str,
    now: f64,
) -> Option<Response<Body>> {
    let params: HashMap<_, _> = form_urlencoded::parse(args.as_bytes()).collect();
    let symbol = params.get("symbol")?.to_ascii_uppercase();
    if !radar_symbol(&symbol, true) {
        return None;
    }
    let us = symbol.starts_with("US.");
    let spec = specs.get(if us { "US" } else { "CN" })?;
    let today = local(now, market_zone(us))?.date_naive();
    let day = match params.get("date").filter(|v| !v.is_empty()) {
        None => today,
        Some(s) => {
            let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
            if d.to_string() != s.as_ref() {
                return None;
            }
            d
        }
    };
    if !(1970..=2037).contains(&day.year()) {
        return None;
    }
    let (open, confirmed, end, last) = opening::times(us, day)?;
    if open as f64 > now + 86400. || (open as f64) < now - lookback as f64 * 86400. {
        return None;
    }
    let day = day.to_string();
    let meta = |name: &str| serde_json::from_str::<String>(spec.metadata.get(name)?.get()).ok();
    let mut provider = meta("provider")?;
    if spec.metadata.get("live_supported")?.get() == "true" {
        let live = meta("live_provider")?;
        if live != provider {
            provider.push('~');
            provider.push_str(&live);
        }
    }
    let scope = revision(&provider, &meta("adjustment")?, us, "", now, &spec.label)?;
    let mut data = IndexMap::<String, Value>::new();
    if now < (confirmed + opening::SETTLE_SECONDS) as f64 {
        for (key, value) in [
            ("date", day.into()),
            ("open_at", open.into()),
            ("confirmed_at", confirmed.into()),
            ("regular_end", end.into()),
            ("day_end", last.into()),
            ("symbol", symbol.into()),
            ("status", "forming".into()),
            ("message", opening::FORMING.into()),
        ] {
            data.insert(key.to_owned(), value);
        }
    } else {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        db.busy_timeout(Duration::from_secs(5)).ok()?;
        let key = opening::key(&scope, &symbol, &day);
        let payload: String = db
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .ok()?;
        data = serde_json::from_str(&payload).ok()?;
        let status = data.get("status")?.as_str()?;
        if !matches!(status, "missing" | "ready")
            || data.get("label")?.as_str()? != spec.label
            || data.get("symbol")?.as_str()? != symbol
            || data.get("date")?.as_str()? != day
            || now - data.get("checked")?.as_f64()?
                >= opening::ttl(day == today.to_string(), status == "missing") as f64
        {
            return None;
        }
        data.insert("source".into(), "nas_cache".into());
        data.insert("stale".into(), false.into());
    }
    for (name, value) in &spec.metadata {
        data.insert(name.clone(), serde_json::from_str(value.get()).ok()?);
    }
    data.insert("series_revision".into(), scope.into());
    let mut json = String::new();
    encode(
        serde_json::value::to_raw_value(&data).ok()?.as_ref(),
        &mut json,
        0,
        Encoding::SettingResponse,
    )?;
    Some(response(StatusCode::OK, "application/json", json))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn formation_and_same_day_negative_cache_have_different_deadlines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chart.db");
        let specs=serde_json::from_str(r#"{"US":{"label":"end","metadata":{"provider":"opend","adjustment":"qfq","live_supported":true,"live_provider":"opend"}}}"#).unwrap();
        let day = "2026-11-03";
        let (_, close, _, _) = opening::times(true, day.parse().unwrap()).unwrap();
        let at = close as f64 + 2.;
        let hit = |time| read(&specs, 365, &path, "symbol=us.spy", time);
        let pending = hit(at - 0.01)
            .unwrap()
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes();
        let value: Value = serde_json::from_slice(&pending).unwrap();
        assert_eq!(value["status"], "forming");
        assert_eq!(value["series_revision"], "opend/qfq/2026-11-03");
        assert!(!path.exists());
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
            .unwrap();
        let insert = |status: &str, label: &str| {
            let record = serde_json::json!({"date":day,"symbol":"US.SPY","status":status,"label":label,"checked":at});
            db.execute(
                "INSERT OR REPLACE INTO settings VALUES(?,?)",
                rusqlite::params![
                    "opening-range.opend/qfq/2026-11-03.US.SPY.2026-11-03",
                    record.to_string()
                ],
            )
            .unwrap();
        };
        assert!(hit(at).is_none());
        insert("missing", "end");
        assert!(hit(at + 29.).is_some());
        assert!(hit(at + 30.).is_none());
        insert("ready", "start");
        assert!(hit(at + 40.).is_none());
        insert("ready", "end");
        let cached = hit(at + 899.)
            .unwrap()
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes();
        let value: Value = serde_json::from_slice(&cached).unwrap();
        assert_eq!(value["source"], "nas_cache");
        assert_eq!(value["stale"], false);
        assert!(hit(at + 900.).is_none());
    }
}
