//! The archive worker publishes its identity and capability at startup; reads use its SQLite journal.
use crate::{http_reply::Reply, review_routes::json_reply};
use nas_market_storage::archive_status as journal;
use rusqlite::Connection;
use serde_json::json;

#[derive(serde::Deserialize)]
pub struct Provider {
    pub source: String,
    pub enabled: bool,
    pub interval_seconds: u64,
}

impl Provider {
    pub fn needs_init(&self, db: &Connection) -> rusqlite::Result<bool> {
        Ok(self.enabled && !journal::initialized(db, &self.source)?)
    }

    pub fn status(&self, db: &Connection, query: &str) -> rusqlite::Result<Reply> {
        let market = form_urlencoded::parse(query.as_bytes())
            .filter(|(key, _)| key == "market")
            .map(|(_, value)| value)
            .last();
        if let Some(invalid) = market.filter(|v| v != "US") {
            return Ok(Reply {
                code: 422,
                json: json!({"detail":[{"type":"literal_error","loc":["query","market"],
                "msg":"Input should be 'US'","input":invalid,"ctx":{"expected":"'US'"}}]})
                .to_string(),
            });
        }
        let data = if self.enabled {
            journal::read(db, &self.source, self.interval_seconds)?
        } else {
            json!({"provider":self.source,"state":"disabled","accounts":[],"interval_seconds":0,
                "last_success":null,"message":"当前未启用券商账户归档"})
        };
        Ok(json_reply(&data))
    }
}

/// The authorized caller holds an immediate transaction until the queued
/// range and its public receipt have both been read.
impl Provider {
    pub fn enqueue(&self, db: &Connection, query: &str) -> rusqlite::Result<Option<Reply>> {
        use chrono::NaiveDate;
        use nas_market_storage::monitor_clock::{local, market_zone};
        let mut market = None;
        let mut start = None;
        let mut end = None;
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "market" => market = Some(value),
                "start" => start = Some(value),
                "end" => end = Some(value),
                _ => {}
            }
        }
        // Unusual date spellings and combined model errors use the schema
        // validator. Nothing has been written at this point.
        let parse = |raw: &str| {
            let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
            (date.to_string() == raw && (1..=9999).contains(&chrono::Datelike::year(&date)))
                .then_some(date)
        };
        let (start, end) = match (start, end) {
            (None, None) => (None, None),
            (a, b) => {
                let (first, last) = (a.as_deref().and_then(parse), b.as_deref().and_then(parse));
                if a.is_some() != first.is_some() || b.is_some() != last.is_some() {
                    return Ok(None);
                }
                (first, last)
            }
        };
        if market.is_some_and(|v| v != "US") {
            return self.status(db, query).map(Some);
        }
        if !self.enabled {
            return Ok(Some(Reply::detail(409, "当前未启用券商账户归档")));
        }
        let Some(today) = local(crate::trade_http::now(), market_zone(true)) else {
            return Ok(None);
        };
        match (start, end) {
            (None, None) => {}
            (Some(a), Some(b)) if a <= b && b <= today.date_naive() && (b - a).num_days() < 90 => {}
            _ => {
                return Ok(Some(Reply::detail(
                    422,
                    "请选择不超过 90 天、截至美东今天的完整起止日期",
                )))
            }
        }
        let start = start.map(|d| d.to_string());
        let end = end.map(|d| d.to_string());
        if self.needs_init(db)? {
            journal::read(db, &self.source, self.interval_seconds)?;
        }
        let (state, first, last): (String, Option<String>, Option<String>) =
            db.query_row(journal::READ_RANGE, [&self.source], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        if matches!(state.as_str(), "queued" | "running") {
            if start.is_some() && (start != first || end != last) {
                return Ok(Some(Reply::detail(
                    409,
                    "已有同步任务，请等待完成后再补拉指定日期",
                )));
            }
        } else {
            db.execute(journal::ENQUEUE, rusqlite::params![start, end, self.source])?;
        }
        self.status(db, query).map(Some)
    }
}

/// This is only an early wake-up. The durable queue survives lost notifications
/// and is polled by the worker even after a restart.
pub fn notify(socket: &std::path::Path, reply: &Reply) {
    if reply.code != 200
        || !serde_json::from_str::<serde_json::Value>(&reply.json)
            .is_ok_and(|v| v["state"] == "queued")
    {
        return;
    }
    let path = socket.with_file_name("scanner.sock");
    tokio::spawn(async move {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            crate::broker_read::exchange(&path, br#"["archive_wake",[]]"#),
        )
        .await;
    });
}
