//! Read chart history and indicator inputs directly from a SQLite snapshot.
//! An expired receipt may have a provider failure in the worker's backoff map.
//! Let that worker resolve ambiguous previews, cache misses and actual fetches.
use crate::{
    cache_status::{revision, PERIODS},
    chart_http::{response, Body},
    http_reply::boolean,
    legacy_json::{encode, float, string, Encoding},
};
use hyper::{Response, StatusCode};
use indexmap::IndexMap;
use nas_market_history::{read_window, Table, Value, Window};
use nas_market_storage::{
    chart_grid::session_parts,
    monitor_clock::{local, market_zone, wall_timestamp},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{collections::HashMap, fmt::Write, path::Path, time::Duration};

#[derive(Deserialize)]
pub struct Config {
    refresh: i64,
    lookback: i64,
    series: HashMap<String, Spec>,
    #[serde(default)]
    opening: HashMap<String, crate::chart_cache_opening::Spec>,
    #[serde(default)]
    indicators: crate::chart_indicators::Settings,
}

#[derive(Deserialize)]
struct Spec {
    default_days: i64,
    retention_days: i64,
    label: String,
    archive_dir: Option<std::path::PathBuf>,
    metadata: IndexMap<String, Box<RawValue>>,
}

// The fill chart permits archived contracts and Beijing listings only on
// bounded date-window requests. Never extend ordinary chart subscriptions.
fn archive_symbol(symbol: &str) -> bool {
    let Some((venue, code)) = symbol.split_once('.') else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    match venue {
        "SH" | "SZ" => code.len() == 8 && digits(code),
        "BJ" => code.len() == 6 && digits(code),
        "US" if code.is_ascii() => {
            let stock = |s: &str| {
                (1..=16).contains(&s.len())
                    && s.as_bytes()[0].is_ascii_uppercase()
                    && s.bytes().all(|c| {
                        c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-')
                    })
            };
            stock(code)
                || code.rfind(['C', 'P']).is_some_and(|i| {
                    i >= 7
                        && stock(&code[..i - 6])
                        && digits(&code[i - 6..i])
                        && (1..=10).contains(&(code.len() - i - 1))
                        && digits(&code[i + 1..])
                })
        }
        _ => false,
    }
}

impl Config {
    pub fn read(
        &self,
        path: &Path,
        endpoint: &str,
        manifest: &str,
        args: &str,
        now: f64,
    ) -> Option<Response<Body>> {
        if endpoint == "/api/opening-range" {
            return crate::chart_cache_opening::read(&self.opening, self.lookback, path, args, now);
        }
        let params: HashMap<_, _> = form_urlencoded::parse(args.as_bytes()).collect();
        let get = |name: &str| params.get(name).map(|s| s.as_ref());
        let recent = endpoint == "/api/bars";
        let fib = endpoint == crate::chart_fibonacci::PATH;
        let preview = recent && boolean(get("prefer_cache").unwrap_or("false"))?;
        let indicator = if endpoint == "/api/indicators" {
            Some(self.indicators.request(
                get("name")?,
                get("params").unwrap_or("{}"),
                get("reset").unwrap_or("session"),
            )?)
        } else {
            None
        };
        if !recent && ((!fib && get("mode").is_none()) || get("period").is_none()) {
            return None;
        }
        let symbol = get("symbol")?;
        // The original history budget treats lowercase mainland prefixes
        // differently. Defer noncanonical input and validation details.
        if !nas_market_storage::scan_scope::radar_symbol(symbol, true)
            && !(endpoint == "/api/bars/window" && archive_symbol(symbol))
        {
            return None;
        }
        let us = symbol.starts_with("US.");
        let market = if us { "US" } else { "CN" };
        let period = get("period").unwrap_or("5m");
        let mode = get("mode").unwrap_or(if fib { "regular" } else { "all" });
        let long = matches!(period, "1d" | "1w" | "1mo");
        if !PERIODS.contains(&period)
            || !matches!(mode, "all" | "extended" | "regular")
            || (!fib && (long || !us) && mode != "regular")
        {
            return None;
        }
        let mode = if fib && (long || !us) {
            "regular"
        } else {
            mode
        };
        let routes: serde_json::Value = serde_json::from_str(manifest).ok()?;
        let route = &routes[market];
        let provider = route["history"].as_str()?;
        let basis = match get("adjustment").filter(|_| indicator.is_none() && !fib) {
            None if indicator.as_ref().is_some_and(|i| i.unadjusted()) => "none",
            Some("none") => "none",
            None => route["adjustment"].as_str()?,
            _ => return None,
        };
        let spec = self.series.get(&format!("{market}:{period}:{basis}"))?;
        let snapshot = std::env::var("NAS_MARKET_SNAPSHOT_DATE").ok();
        let offline = spec.archive_dir.is_some();
        if offline && (provider != "tencent_archive" || basis != "none") {
            return None;
        }
        let label = std::env::var("OPENING_RANGE_BAR_LABEL").unwrap_or_else(|_| "end".into());
        let scope = revision(provider, basis, us, period, now, &label)?;
        let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        db.busy_timeout(Duration::from_secs(5)).ok()?;
        let tx = db.transaction().ok()?;

        let series = [scope.as_str(), symbol, period, mode];
        let history_seconds = self.lookback.max(spec.retention_days).checked_mul(86400)?;
        let cutoff = (now as i64).checked_sub(history_seconds)?;
        let coverage = |left, right| {
            nas_market_history::coverage::covering_start_in(&tx, series, left, right, now - 86400.)
                .ok()
                .flatten()
        };
        let mut suffix = String::new();
        let mut page = None;
        let window = match endpoint {
            "/api/bars/window" => {
                let start = get("start")?.parse::<i64>().ok()?;
                let end = get("end")?.parse::<i64>().ok()?;
                if start >= end
                    || end.checked_sub(start)? > 31 * 86400
                    || end as f64 > now + 86400.
                    || (start as f64) < now - history_seconds as f64
                {
                    return None;
                }
                coverage(start, end)?;
                Window::Range {
                    since: start,
                    through: end,
                }
            }
            "/api/bars/older" => {
                let before = get("before")?.parse::<i64>().ok()?;
                if before <= 0 || before > now as i64 + 86400 {
                    return None;
                }
                let limit = get("limit")
                    .unwrap_or("1000")
                    .parse::<i64>()
                    .ok()?
                    .clamp(1, 2000);
                let floor = if before <= cutoff {
                    before
                } else {
                    coverage(before - 1, before - 1)?
                };
                // Do not jump a gap to an older, disconnected window.
                page = Some(if before <= cutoff {
                    before
                } else {
                    floor.max(cutoff)
                });
                let since = (now as i64)
                    .checked_sub(self.lookback.checked_mul(86400)?)?
                    .max(floor);
                Window::Before {
                    since,
                    before,
                    limit,
                }
            }
            "/api/bars" | "/api/indicators" | crate::chart_fibonacci::PATH => {
                let forced = recent && boolean(get("refresh").unwrap_or("false"))?;
                if forced && !preview && snapshot.is_none() {
                    return None;
                }
                let (limit, days) = if fib {
                    crate::chart_fibonacci::window(us, period)?
                } else {
                    let limit = get("limit")
                        .filter(|_| recent)
                        .unwrap_or("5000")
                        .parse::<i64>()
                        .ok()?
                        .clamp(1, 10000);
                    let days = get("days")
                        .map(str::parse::<i64>)
                        .transpose()
                        .ok()?
                        .unwrap_or(spec.default_days);
                    (limit, days)
                };
                let days = days.max(1).min(spec.retention_days);
                // V1 subtracts whole New York calendar days even for Shanghai bars.
                let zone = market_zone(true);
                let wall = local(now, zone)?
                    .naive_local()
                    .checked_sub_signed(chrono::Duration::try_days(days)?)?;
                let since = wall_timestamp(zone, wall)?;
                let receipt = tx
                    .query_row(
                        "SELECT requested_days,last_success FROM cache_sync
            WHERE scope=? AND symbol=? AND period=? AND mode=?",
                        [&scope, symbol, period, mode],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
                    )
                    .optional()
                    .ok()?;
                let (known, success) = receipt.unwrap_or((0, 0.));
                let age = now - success;
                // Near expiry the worker's monotonic clock is authoritative.
                if snapshot.is_none() && !forced
                    && (known < days
                        || !age.is_finite()
                        || age < 0.
                        || age + 1. >= self.refresh as f64)
                {
                    return None;
                }
                if let Some(date) = &snapshot {
                    write!(suffix, r#","stale":true,"revalidate":false,"source":"nas_cache","history_notice":"离线快照 {date}，未连接实时行情""#).ok()?;
                } else if preview {
                    let stale = forced || offline;
                    write!(suffix,",\"stale\":{stale},\"revalidate\":{forced},\"source\":\"nas_cache\",\"last_success\":").ok()?;
                    if receipt.is_none() {
                        suffix.push('0')
                    } else {
                        suffix.push_str(&float(success)?)
                    }
                } else if offline {
                    suffix.push_str(r#","stale":true,"source":"nas_cache""#);
                } else {
                    suffix.push_str(r#","stale":false,"source":"nas_cache""#);
                }
                Window::Recent { since, limit }
            }
            _ => return None,
        };
        let table = read_window(&tx, &scope, symbol, period, mode, window).ok()?;
        drop(tx);
        if (recent || indicator.is_some()) && table.rows.is_empty() {
            return None;
        }
        if fib {
            return crate::chart_fibonacci::calculate(
                table,
                provider,
                &spec.label,
                us,
                long,
                mode,
                offline,
            );
        }
        if let Some(request) = indicator {
            let out = request.calculate(table, provider, &spec.label, us, long)?;
            return Some(response(StatusCode::OK, "application/json", out));
        }
        if let Some(fallback) = page {
            let cursor = if let Some(first) = table.rows.first() {
                let column = table.columns.iter().position(|name| name == "time")?;
                let Value::Integer(stamp) = first[column] else {
                    return None;
                };
                stamp
            } else {
                fallback
            };
            write!(
                suffix,
                ",\"next_before\":{cursor},\"has_more\":{}",
                cursor > cutoff
            )
            .ok()?;
        }
        let mut out = String::with_capacity(table.rows.len() * 350);
        out.push_str("{\"bars\":[");
        project(&mut out, table, provider, basis, &spec.label, us, long)?;
        out.push(']');
        out.push_str(&suffix);
        for (key, value) in &spec.metadata {
            out.push(',');
            string(&mut out, key, Encoding::Compact)?;
            out.push(':');
            out.push_str(value.get());
        }
        out.push_str(",\"series_revision\":");
        string(&mut out, &scope, Encoding::Compact)?;
        if let Some(directory) = &spec.archive_dir {
            use nas_market_storage::tencent::{self, Error};
            // Never hold the SQLite snapshot while reading the archive file.
            let (day, notice) = match tencent::read(directory, symbol) {
                Ok(history) => (Some(history.last.clone()), tencent::notice(&history.last)),
                Err(Error::Invalid(message)) => (None, message),
                Err(Error::Compatibility(_)) => return None,
            };
            if !recent {
                out.push_str(r#","stale":true"#);
            }
            out.push_str(",\"archive_as_of\":");
            out.push_str(&serde_json::to_string(&day).ok()?);
            out.push_str(",\"history_notice\":");
            string(&mut out, &notice, Encoding::Compact)?;
        }
        out.push('}');
        Some(response(StatusCode::OK, "application/json", out))
    }
}

fn project(
    out: &mut String,
    table: Table,
    provider: &str,
    basis: &str,
    label: &str,
    us: bool,
    long: bool,
) -> Option<()> {
    let mut sessions = HashMap::new();
    let mut info = String::from(",\"adjustment\":");
    string(&mut info, basis, Encoding::Compact)?;
    info.push_str(",\"provider\":");
    string(&mut info, provider, Encoding::Compact)?;
    info.push_str(",\"bar_label\":");
    string(&mut info, label, Encoding::Compact)?;
    let keys = table
        .columns
        .iter()
        .map(|name| serde_json::to_string(name))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    for (index, row) in table.rows.into_iter().enumerate() {
        if index > 0 {
            out.push(',')
        }
        out.push('{');
        let mut first = true;
        let mut stamp = None;
        let mut extra = None;
        for ((name, key), cell) in table.columns.iter().zip(&keys).zip(row) {
            match (name.as_str(), &cell) {
                ("scope", _) | ("extra_fields" | "origin", Value::Null) => continue,
                ("origin", Value::Text(source)) if source.is_empty() || source == provider => {
                    continue
                }
                ("extra_fields", Value::Text(_)) => {
                    extra = Some(cell);
                    continue;
                }
                // Alternate origins need the live provider's own time label.
                (
                    "origin" | "extra_fields" | "provider" | "session" | "adjustment" | "bar_label"
                    | "fields" | "session_date" | "calendar_date" | "trade_date",
                    _,
                ) => return None,
                ("time", Value::Integer(value)) => stamp = Some(*value),
                _ => {}
            }
            if !first {
                out.push(',')
            }
            first = false;
            out.push_str(key);
            out.push(':');
            match cell {
                Value::Integer(v) => write!(out, "{v}").ok()?,
                Value::Real(v) => out.push_str(&float(v)?),
                Value::Text(v) => string(out, &v, Encoding::Compact)?,
                Value::Null => out.push_str("null"),
                Value::Blob(_) => return None,
            }
        }
        if let Some(Value::Text(text)) = extra {
            if !text.is_empty() {
                fields(out, &text)?;
            }
        }
        out.push_str(&info);
        let (kind, day, trade) = session_parts(stamp?.checked_sub(i64::from(label == "end"))?, us)?;
        let kind = if long { "regular" } else { kind };
        let suffix=sessions.entry((kind,day,trade)).or_insert_with(||format!(
            ",\"session\":\"{kind}\",\"calendar_date\":\"{day}\",\"trade_date\":\"{trade}\",\"session_date\":\"{trade}:{kind}\"}}"));
        out.push_str(suffix);
    }
    Some(())
}

fn fields(out: &mut String, text: &str) -> Option<()> {
    let data: IndexMap<String, &RawValue> = serde_json::from_str(text).ok()?;
    let mut seen = false;
    for (key, value) in data {
        if key == "_observed_at" {
            continue;
        }
        if seen {
            out.push(',')
        } else {
            out.push_str(",\"fields\":{");
            seen = true;
        }
        string(out, &key, Encoding::Compact)?;
        out.push(':');
        encode(value, out, 1, Encoding::Compact)?;
    }
    if seen {
        out.push('}')
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn fibonacci_uses_confirmed_session_bars_and_its_own_window() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chart.db");
        nas_market_history::lifecycle::initialize(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        let config: Config = serde_json::from_str(r#"{
            "refresh":120,"lookback":3650,
            "series":{"US:1m:none":{"default_days":1,"retention_days":30,"label":"end","metadata":{}}}
        }"#).unwrap();
        let start = chrono::DateTime::parse_from_rfc3339("2026-03-09T09:30:00-04:00")
            .unwrap()
            .timestamp();
        let now = start + 720;
        let read = |time: i64| {
            config.read(
                &path,
                crate::chart_fibonacci::PATH,
                r#"{"US":{"history":"opend","adjustment":"none"}}"#,
                "symbol=US.SPY&period=1m&days=1&limit=1&adjustment=qfq",
                time as f64,
            )
        };
        // End-labelled 09:30 is premarket. The last candle would invalidate the high.
        for (i, price) in [300, 108, 106, 101, 104, 108, 112, 116, 119, 117, 115, 10000]
            .into_iter()
            .enumerate()
        {
            db.execute(
                "INSERT INTO bars(scope,symbol,period,mode,time,open,high,low,close)
                VALUES('opend/none/stable','US.SPY','1m','regular',?1,?2,?2+1,?2-1,?2)",
                rusqlite::params![start + i as i64 * 60, price],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO cache_sync VALUES('opend/none/stable','US.SPY','1m','regular',5,?)",
            [now - 1],
        )
        .unwrap();
        assert!(read(now).is_none());
        db.execute("UPDATE cache_sync SET requested_days=6", [])
            .unwrap();
        let bytes = read(now).unwrap().collect().await.unwrap().to_bytes();
        let result: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let grid = &result["fibonacci"];
        assert_eq!(
            grid["points"],
            serde_json::json!([
            {"time":start+180,"price":100.0},{"time":start+480,"price":120.0}])
        );
        assert_eq!(grid["levels"][4]["price"], 107.64);
        assert_eq!(grid["extend_by_default"], false);
        assert_eq!(result["stale"], false);
        assert!(read(now + 120).is_none());
    }

    #[tokio::test]
    async fn offline_archive_reports_coverage_and_keeps_cached_bars() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chart.db");
        let file = dir.path().join("sh600000.json");
        nas_market_history::lifecycle::initialize(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch("INSERT INTO cache_sync VALUES('tencent_archive/none/stable','SH.600000','1d','regular',100,1799999999);
            INSERT INTO bars(scope,symbol,period,mode,time,close,origin) VALUES('tencent_archive/none/stable','SH.600000','1d','regular',1799999500,10.78,'tencent_archive');").unwrap();
        let config:Config=serde_json::from_str(&serde_json::json!({
            "refresh":120,"lookback":3650,
            "series":{"CN:1d:none":{"default_days":5,"retention_days":1000,"label":"start",
            "archive_dir":dir.path(),"metadata":{"provider":"tencent_archive","adjustment":"none","live_supported":false}}}
        }).to_string()).unwrap();
        let read = async || {
            let reply = config
                .read(
                    &path,
                    "/api/bars",
                    r#"{"CN":{"history":"tencent_archive","adjustment":"none"}}"#,
                    "symbol=SH.600000&period=1d&mode=regular&prefer_cache=true",
                    1800000000.,
                )
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(&reply.collect().await.unwrap().to_bytes())
                .unwrap()
        };
        std::fs::write(
            &file,
            r#"{"raw":[[["2026-11-16","10.45","10.78","10.78","10.39","964157"]]]}"#,
        )
        .unwrap();
        let current = read().await;
        assert_eq!(current["archive_as_of"], "2026-11-16");
        assert_eq!(current["stale"], true);
        assert_eq!(current["revalidate"], false);
        std::fs::write(&file, r#"{"raw":[[["2026-11-17",10,11,11,9,23]]]}"#).unwrap();
        assert_eq!(read().await["archive_as_of"], "2026-11-17");
        std::fs::remove_file(&file).unwrap();
        let missing = read().await;
        assert!(missing["archive_as_of"].is_null());
        assert_eq!(
            missing["history_notice"],
            "腾讯归档中没有 SH.600000 的日线文件"
        );
        assert_eq!(missing["bars"][0]["close"], 10.78);
    }

    #[test]
    fn archive_window_contracts_are_not_general_subscriptions() {
        for valid in [
            "US.AAPL270115C200000",
            "US.BRK-B",
            "BJ.430047",
            "SH.10000001",
            "SZ.10000001",
        ] {
            assert!(archive_symbol(valid));
        }
        for invalid in [
            "US.1BAD",
            "US.AAPL270115C20000000000",
            "SH.1000000X",
            "BJ.4300471",
            "US.🚫",
        ] {
            assert!(!archive_symbol(invalid));
        }
    }

    #[tokio::test]
    async fn page_reads_require_contiguous_coverage() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("bars.db");
        nas_market_history::lifecycle::initialize(&db).unwrap();
        let connection = Connection::open(&db).unwrap();
        let manifest = r#"{"US":{"history":"opend","adjustment":"none"}}"#;
        let config:Config=serde_json::from_str(r#"{
            "refresh":120,"lookback":3650,
            "series":{"US:5m:none":{"default_days":5,"retention_days":30,"label":"end","metadata":{}}}
        }"#).unwrap();
        let now = 1_800_000_000.;
        let page = |endpoint: &str, query: &str| {
            config.read(
                &db,
                endpoint,
                manifest,
                &format!("symbol=US.SPY&period=5m&mode=all&{query}"),
                now,
            )
        };
        let window = "/api/bars/window";
        let older = "/api/bars/older";
        connection
            .execute_batch(
                "INSERT INTO history_windows VALUES
            ('opend/none/stable','US.SPY','5m','all',1799999000,1800000000,1799999999);
            INSERT INTO bars(scope,symbol,period,mode,time) VALUES
            ('opend/none/stable','US.SPY','5m','all',1799998000),
            ('opend/none/stable','US.SPY','5m','all',1799999500),
            ('opend/none/stable','US.SPY','5m','all',1800000000);",
            )
            .unwrap();
        assert!(page(window, "start=1799998000&end=1800000000").is_none());
        assert!(page(older, "before=1799999000").is_none());
        let read = async |reply: Response<Body>| {
            serde_json::from_slice::<serde_json::Value>(&reply.collect().await.unwrap().to_bytes())
                .unwrap()
        };
        let range = read(page(window, "start=1799999500&end=1800000000").unwrap()).await;
        assert_eq!(range["bars"].as_array().unwrap().len(), 2);
        let previous = read(page(older, "before=1800000000").unwrap()).await;
        assert_eq!(previous["bars"].as_array().unwrap().len(), 1);
        assert_eq!(previous["next_before"], 1799999500);
        let empty = read(page(older, "before=1799999500").unwrap()).await;
        assert_eq!(empty["next_before"], 1799999000);
        assert_eq!(empty["has_more"], true);
    }

    #[tokio::test]
    async fn chart_preview_obeys_receipt_and_end_label() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("chart.sqlite");
        nas_market_history::lifecycle::initialize(&db).unwrap();
        let manifest = r#"{"US":{"history":"opend","adjustment":"qfq"}}"#;
        let config: Config = serde_json::from_str(
            r#"{
            "refresh":120,"lookback":3650,
            "series":{"US:5m:none":{"default_days":5,"retention_days":30,"label":"end",
                "metadata":{"provider":"opend","adjustment":"none","live_supported":false}}}
        }"#,
        )
        .unwrap();
        let stamp = chrono::DateTime::parse_from_rfc3339("2026-03-09T09:30:00-04:00")
            .unwrap()
            .timestamp();
        let now = (stamp + 3600) as f64;
        let connection = Connection::open(&db).unwrap();
        let query = "symbol=US.SPY&adjustment=none&prefer_cache=true&limit=2";
        let read = |q: &str| config.read(&db, "/api/bars", manifest, q, now);
        for time in [stamp - 300, stamp, stamp + 300] {
            connection
                .execute(
                    "INSERT INTO bars(scope,symbol,period,mode,time,open,high,low,close,volume,extra_fields)
                VALUES('opend/none/stable','US.SPY','5m','all',?,12,13,11,12.5,42,?)",
                    rusqlite::params![time, r#"{"_observed_at":10,"amount":2.5}"#],
                )
                .unwrap();
        }
        assert!(read(query).is_none());
        connection
            .execute(
                "INSERT INTO cache_sync VALUES('opend/none/stable','US.SPY','5m','all',5,?)",
                [now - 10.],
            )
            .unwrap();
        let data = read(query).unwrap().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(value["series_revision"], "opend/none/stable");
        assert_eq!(value["revalidate"], false);
        assert_eq!(value["bars"].as_array().unwrap().len(), 2);
        assert_eq!(value["bars"][0]["session_date"], "2026-03-09:pre");
        assert_eq!(value["bars"][1]["session"], "regular");
        assert_eq!(
            value["bars"][1]["fields"],
            serde_json::json!({"amount":2.5})
        );
        assert_eq!(value["bars"][1]["close"], 12.5);
        assert!(read(&format!("{query}&days=6")).is_none());
        let ordinary = "symbol=US.SPY&adjustment=none&limit=2";
        for q in [ordinary, &format!("{query}&prefer_cache=false")] {
            let data = read(q).unwrap().collect().await.unwrap().to_bytes();
            let normal: serde_json::Value = serde_json::from_slice(&data).unwrap();
            assert_eq!(normal["bars"], value["bars"]);
            assert_eq!(normal["stale"], false);
            assert_eq!(normal["source"], "nas_cache");
            assert!(normal.get("last_success").is_none() && normal.get("revalidate").is_none());
        }
        assert!(read(&format!("{ordinary}&refresh=true")).is_none());
        assert!(read(&format!("{ordinary}&days=6")).is_none());
        assert!(config
            .read(&db, "/api/bars", manifest, ordinary, now + 120.)
            .is_none());

        let native = |args: &str| {
            config.read(
                &db,
                "/api/indicators",
                r#"{"US":{"history":"opend","adjustment":"none"}}"#,
                &format!("symbol=US.SPY&period=5m&mode=all&name={args}"),
                now,
            )
        };
        let result = native("sma&limit=1&params=%7B%22period%22%3A2%7D")
            .unwrap()
            .collect()
            .await
            .unwrap()
            .to_bytes();
        let result: serde_json::Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(
            result,
            serde_json::json!({"time":[stamp-300,stamp,stamp+300],"values":{"main":[null,12.5,12.5]},"stale":false})
        );
        assert!(native("SMA&params=%5B%5D").is_none());
        assert!(native("UNKNOWN").is_none());
        assert!(native("VWAP&days=6").is_none());
        assert!(native("INSTITUTION_TREND").is_none());
        assert!(native("YAOGU_BUY").is_some());
        let data = read(&format!("{query}&refresh=true"))
            .unwrap()
            .collect()
            .await
            .unwrap()
            .to_bytes();
        let forced: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(forced["revalidate"], true);
        assert_eq!(forced["stale"], true);
    }
}
