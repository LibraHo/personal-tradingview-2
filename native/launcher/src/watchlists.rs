//! Scanner watchlists and cached scope previews.
use crate::{http_reply::Reply, legacy_json::stored};
pub(super) use nas_market_storage::watchlists::{groups, Sources};
use nas_market_storage::watchlists::{load, markets, selection, Object, Target, Watchlist};
use rusqlite::{types::Value, Connection};

pub fn read(db: &Connection, query: &str, sources: &Sources) -> rusqlite::Result<Option<Reply>> {
    let market = form_urlencoded::parse(query.as_bytes())
        .filter(|(k, _)| k == "market")
        .map(|(_, v)| v)
        .last();
    let Ok(scopes) = markets(market.as_deref()) else {
        return Ok(Some(Reply::detail(422, "市场须为 US 或 CN")));
    };
    Ok(
        load(db, market.as_deref(), scopes, sources)?.and_then(|watch| {
            serde_json::to_string(&watch)
                .ok()
                .and_then(|s| stored(Value::Text(s), true))
                .map(|json| Reply { code: 200, json })
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_market_sources_use_the_last_label_and_first_seen_order() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(r#"
            CREATE TABLE settings(key TEXT, value TEXT);
            CREATE TABLE radar_cache(key TEXT,payload TEXT);
            CREATE TABLE symbol_names(symbol TEXT,name TEXT);
            CREATE TABLE scan_symbol_labels(source TEXT,capability TEXT,symbol TEXT,name TEXT);
            INSERT INTO radar_cache VALUES('catalog:US:a','{"rows":[{"symbol":"US.Z","name":"catalog"},{"symbol":"US.A","name":"A"}]}');
            INSERT INTO radar_cache VALUES('catalog:CN:b','{"rows":[{"symbol":"SH.600000","name":"other"}]}');
            INSERT INTO symbol_names VALUES('US.Z','updated'),('SH.600000','wrong');
            INSERT INTO scan_symbol_labels VALUES('archive','names','SH.600000','沪'),('disabled','names','US.Z','wrong');
            INSERT INTO settings VALUES('workspace','{"groups":[{"id":"fav","name":"收藏"}]}');
        "#).unwrap();
        let sources = [
            ("US".into(), [Some("opend".into()), Some("opend".into())]),
            (
                "CN".into(),
                [Some("disabled".into()), Some("archive".into())],
            ),
        ]
        .into();
        assert_eq!(
            read(&db, "", &sources).unwrap().unwrap().json,
            r#"{"groups":[{"id":"US:fav","name":"收藏","market":"US"}],"names":{"SH.600000":"沪","US.Z":"updated","US.A":"A"}}"#
        );
        assert_eq!(
            read(&db, "market=CN", &sources).unwrap().unwrap().json,
            r#"{"groups":[],"names":{"SH.600000":"沪"}}"#
        );
    }
}

fn render(watch: &Watchlist, body: &Object, market: Option<&str>) -> Option<Reply> {
    let rows = match selection(watch, body, market)? {
        Err(reason) => return Some(Reply::detail(422, &reason)),
        Ok(rows) => rows,
    };
    if rows.is_empty() {
        return Some(Reply::detail(422, "扫描范围为空"));
    }
    if rows.len() > 10_000 {
        return Some(Reply::detail(422, "扫描范围超过 10000"));
    }
    #[derive(serde::Serialize)]
    struct Preview<'a> {
        rows: Vec<Target>,
        total: usize,
        market: Option<&'a str>,
    }
    let total = rows.len();
    let json = serde_json::to_string(&Preview {
        rows,
        total,
        market,
    })
    .ok()?;
    Some(Reply { code: 200, json })
}

pub fn preview(
    db: &Connection,
    body: &Object,
    sources: &Sources,
) -> rusqlite::Result<Option<Reply>> {
    let market: Option<String> = match body.get("market") {
        Some(raw) => match serde_json::from_str(raw.get()) {
            Ok(v) => v,
            Err(_) => return Ok(Some(Reply::detail(422, "市场须为 US 或 CN"))),
        },
        None => None,
    };
    let Ok(scopes) = markets(market.as_deref()) else {
        return Ok(Some(Reply::detail(422, "市场须为 US 或 CN")));
    };
    Ok(load(db, market.as_deref(), scopes, sources)?
        .and_then(|watch| render(&watch, body, market.as_deref())))
}
