//! Read a fresh OpenD snapshot only after the browser or scoped API access check.
//! Other providers, expired snapshots and malformed legacy records stay with the worker.
use crate::legacy_json::{encode, Encoding};
use chrono::{Datelike, NaiveDate};
use indexmap::IndexMap;
use nas_market_storage::{chart_grid, radar::*, scan_scope::radar_symbol};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, value::RawValue, Value};
use std::{collections::BTreeMap, path::Path, time::Duration};

#[derive(Clone)]
pub struct Request {
    market: &'static str,
    capability: &'static str,
    item: Item,
}

#[derive(Clone)]
enum Item {
    Snapshot(String, i64),
    Etfs,
    Grid {
        key: String,
        period: String,
        mode: String,
        label: String,
        day: String,
    },
}

fn market(code: &str) -> Option<&'static str> {
    match code {
        "US" => Some("US"),
        "CN" => Some("CN"),
        _ => None,
    }
}

impl Request {
    pub fn parse(command: &Value) -> Option<Self> {
        let args = &command[1];
        let arg = |i: usize| args[i].as_str();
        let for_symbol = |symbol: &str| {
            if symbol.starts_with("US.") {
                "US"
            } else {
                "CN"
            }
        };
        let (market, capability, item) = match command[0].as_str()? {
            "time_grid" => {
                let (symbol, period, mode, day, label) =
                    (arg(0)?, arg(1)?, arg(2)?, arg(3)?, arg(4)?);
                let anchor = day.parse::<NaiveDate>().ok()?;
                if !radar_symbol(symbol, true)
                    || !(1970..2100).contains(&anchor.year())
                    || !crate::cache_status::PERIODS.contains(&period)
                    || !matches!(mode, "regular" | "extended" | "all")
                    || !matches!(label, "start" | "end" | "date")
                {
                    return None;
                }
                let m = for_symbol(symbol);
                let (first, end) = calendar_window(anchor, period)?;
                (
                    m,
                    "trading_days",
                    Item::Grid {
                        key: calendar_key(m, first, end),
                        period: period.into(),
                        mode: mode.into(),
                        label: label.into(),
                        day: day.into(),
                    },
                )
            }
            "sector" | "radar" => match arg(0)? {
                "catalog" => {
                    let (m, kind) = (market(arg(1)?)?, arg(2)?);
                    let item = match kind {
                        "industry" | "other" | "concept" => {
                            Item::Snapshot(format!("catalog:{m}:{kind}"), DIRECTORY_TTL)
                        }
                        "etf" if m == "US" => Item::Etfs,
                        _ => return None,
                    };
                    (m, "catalog", item)
                }
                "members" => {
                    let symbol = arg(1)?;
                    if !radar_symbol(symbol, false) {
                        return None;
                    }
                    (
                        for_symbol(symbol),
                        "members",
                        Item::Snapshot(format!("members:{symbol}"), DIRECTORY_TTL),
                    )
                }
                "heatmap" => {
                    let (m, kind, page) = (market(arg(1)?)?, arg(2)?, arg(3)?);
                    if !matches!(kind, "industry" | "concept" | "theme")
                        || page.chars().count() > 2048
                    {
                        return None;
                    }
                    (
                        m,
                        "heatmap",
                        Item::Snapshot(format!("heatmap:{m}:{kind}:{page}"), MARKET_TTL),
                    )
                }
                "emotion" => {
                    let (m, symbol) = (market(arg(1)?)?, arg(2)?);
                    if !symbol.is_empty() && !radar_symbol(symbol, false) {
                        return None;
                    }
                    (
                        m,
                        "emotion",
                        Item::Snapshot(format!("emotion:{m}:{symbol}"), MARKET_TTL),
                    )
                }
                _ => return None,
            },
            _ => return None,
        };
        Some(Self {
            market,
            capability,
            item,
        })
    }

    pub fn read(&self, path: &Path, manifest: &str, now: f64) -> Option<Vec<u8>> {
        let routes: Value = serde_json::from_str(manifest).ok()?;
        let route = &routes[self.market];
        if route[self.capability] != "opend" {
            return None;
        }
        let cached = |key: &str, ttl: i64| -> Option<(f64, String)> {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
            db.busy_timeout(Duration::from_secs(5)).ok()?;
            let (updated, payload): (f64, String) = db
                .query_row(READ, [key], |r| Ok((r.get(0)?, r.get(1)?)))
                .ok()?;
            (updated.is_finite() && now - updated < ttl as f64).then_some((updated, payload))
        };
        match &self.item {
            Item::Etfs => {
                let rows:Vec<_>=US_SECTORS.iter().map(|(code,name)|json!({"symbol":format!("US.{code}"),"name":name,"kind":"etf","instrument":"行业 ETF"})).collect();
                serde_json::to_vec(&json!({"rows":rows,"source":"State Street 行业 ETF / OpenD 行情","updated":null,"stale":false,"provider":"opend"})).ok()
            }
            Item::Grid {
                key,
                period,
                mode,
                label,
                day,
            } => {
                // The Alpaca overnight flag is a provider property. Delegate
                // unknown combinations instead of inventing overnight slots.
                if mode == "all"
                    && !matches!(
                        route["history"].as_str(),
                        Some("opend" | "disabled" | "tencent_archive")
                    )
                {
                    return None;
                }
                let (_, payload) = cached(key, DIRECTORY_TTL)?;
                let value: Value = serde_json::from_str(&payload).ok()?;
                let mut days = BTreeMap::new();
                for (iso, kind) in value["days"].as_object()? {
                    let date = iso.parse::<NaiveDate>().ok()?;
                    if date.to_string() != *iso || !(1970..2102).contains(&date.year()) {
                        return None;
                    }
                    days.insert(date, kind.as_str()?.to_owned());
                }
                let times = chart_grid::project(&days, self.market, period, mode, label, day)?;
                serde_json::to_vec(&json!({"times":times})).ok()
            }
            Item::Snapshot(key, ttl) => {
                let (updated, payload) = cached(key, *ttl)?;
                let mut fields: IndexMap<String, Box<RawValue>> =
                    serde_json::from_str(&payload).ok()?;
                let source: Option<String> =
                    serde_json::from_str(fields.get("source")?.get()).ok()?;
                if source.as_deref().unwrap_or("").is_empty() {
                    return None;
                }
                fields.insert(
                    "updated".into(),
                    serde_json::value::to_raw_value(&updated).ok()?,
                );
                fields.insert(
                    "stale".into(),
                    serde_json::value::to_raw_value(&false).ok()?,
                );
                fields.insert(
                    "provider".into(),
                    serde_json::value::to_raw_value("opend").ok()?,
                );
                let raw = serde_json::value::to_raw_value(&fields).ok()?;
                let mut out = String::with_capacity(payload.len() + 64);
                encode(&raw, &mut out, 0, Encoding::Compact)?;
                Some(out.into_bytes())
            }
        }
    }
}
