//! Read-only chart analysis endpoints shared by the HTTP and HTTPS listeners.
use crate::chart_http::{response, Body};
use hyper::{Method, Request, Response, StatusCode};
use nas_market_settings::analysis;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::{path::Path, time::Duration};

pub enum Read {
    Menu { symbol: String, period: String },
    Archive(crate::report_archive::Read),
}
impl Read {
    pub fn parse(req: &Request<Body>, path: &str) -> Option<Self> {
        if req.method() != Method::GET {
            return None;
        }
        let suffix = req.uri().path().strip_prefix(path)?;
        if !suffix.is_empty() {
            return crate::report_archive::Read::parse(req, &format!("{path}/archive"))
                .map(Self::Archive);
        }
        let mut symbol = None;
        let mut period = None;
        for (k, v) in form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes()) {
            match k.as_ref() {
                "symbol" => symbol = Some(v.into_owned()),
                "period" => period = Some(v.into_owned()),
                _ => {}
            }
        }
        let period = period?;
        analysis::PERIODS
            .contains(&period.as_str())
            .then_some(Self::Menu {
                symbol: symbol?,
                period,
            })
    }

    pub fn read(self, path: &Path, market: bool) -> Option<Response<Body>> {
        let (symbol, period) = match self {
            Self::Archive(report) => return report.read(path, market),
            Self::Menu { symbol, period } => (symbol, period),
        };
        if !nas_market_storage::scan_scope::radar_symbol(&symbol, true) {
            return Some(response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "application/json",
                r#"{"detail":"无效的图表标的"}"#,
            ));
        }
        let mut db = if market {
            nas_market_storage::open_wal(path).ok()?
        } else {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).ok()?;
            db.busy_timeout(Duration::from_secs(10)).ok()?;
            db
        };
        nas_market_storage::ledger::ensure_schema(&mut db).ok()?;
        // A status query needs only presence. Keep credentials out of the response and the query result.
        let config = db
            .query_row(
                "SELECT provider,
                        typeof(url)='text' AND typeof(token)='text' AND typeof(agent)='text',
                        url<>'' AND token<>''
                 FROM plan_fill_settings WHERE id=1",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()
            .ok()?;
        let enabled = match config
            .as_ref()
            .map(|(p, text, ready)| (p.as_str(), text, ready))
        {
            Some(("local", _, _)) => false,
            Some((p, true, ready)) if !nas_market_trading::destination::protocol(p).is_empty() => *ready,
            Some((p, false, _)) if !nas_market_trading::destination::protocol(p).is_empty() => return None,
            _ => ["OPENCLAW_BASE_URL", "OPENCLAW_GATEWAY_TOKEN"]
                .iter()
                .all(|k| {
                    std::env::var(k).is_ok_and(|s| {
                        s.chars()
                            .any(|c| !c.is_whitespace() && !('\u{1c}'..='\u{1f}').contains(&c))
                    })
                }),
        };
        let (higher, defaults) =
            analysis::reference_periods(&analysis::PERIODS, !symbol.starts_with("US."), &period)?;
        #[derive(Serialize)]
        struct Options<'a> {
            enabled: bool,
            higher: Vec<&'a str>,
            comparisons: Vec<&'a str>,
            defaults: Vec<&'a str>,
            indicators: indexmap::IndexMap<&'a str, &'a str>,
        }
        let data = Options {
            enabled,
            higher,
            comparisons: analysis::PERIODS.into_iter().filter(|p| {
                if symbol.starts_with("US.") {
                    *p != period
                } else {
                    *p != "240m" && *p != if period == "240m" { "1d" } else { period.as_str() }
                }
            }).collect(),
            defaults,
            indicators: analysis::LABELS.into_iter().collect(),
        };
        Some(response(
            StatusCode::OK,
            "application/json",
            serde_json::to_vec(&data).ok()?,
        ))
    }
}
