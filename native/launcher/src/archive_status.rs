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
