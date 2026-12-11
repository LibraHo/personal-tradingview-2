//! Scanner watch groups and cached display names, in V1 provider and insertion order.
use crate::{
    http_reply::Reply,
    legacy_json::{json_bytes, stored},
};
use indexmap::IndexMap;
use rusqlite::{types::Value, Connection, OptionalExtension};
use serde_json::value::{to_raw_value, RawValue};
use std::collections::HashMap;

pub type Sources = HashMap<String, [Option<String>; 2]>;
type Object = IndexMap<String, Box<RawValue>>;

pub(super) fn groups(workspace: Object, market: Option<&str>) -> Option<Vec<Object>> {
    let markets = match workspace.get("markets") {
        Some(raw) => serde_json::from_str::<IndexMap<String, Box<RawValue>>>(raw.get()).ok()?,
        None => [("US".to_owned(), to_raw_value(&workspace).ok()?)].into(),
    };
    let mut groups = Vec::new();
    for (key, data) in markets {
        if market.is_some_and(|s| s != key) {
            continue;
        }
        let data: Object = serde_json::from_str(data.get()).ok()?;
        let Some(raw) = data.get("groups") else {
            continue;
        };
        for mut group in serde_json::from_str::<Vec<Object>>(raw.get()).ok()? {
            let id: String = serde_json::from_str(group.get("id")?.get()).ok()?;
            group.insert("id".into(), to_raw_value(&format!("{key}:{id}")).ok()?);
            group.insert("market".into(), to_raw_value(&key).ok()?);
            groups.push(group);
        }
    }
    Some(groups)
}

fn catalog(names: &mut IndexMap<String, String>, raw: Value) -> Option<()> {
    let payload: Object = serde_json::from_slice(&json_bytes(raw)?).ok()?;
    if let Some(rows) = payload.get("rows") {
        for row in serde_json::from_str::<Vec<Object>>(rows.get()).ok()? {
            let Some(name) = row.get("name") else {
                continue;
            };
            if name.get() == "null" {
                continue;
            }
            let name: String = serde_json::from_str(name.get()).ok()?;
            if !name.is_empty() {
                names.insert(serde_json::from_str(row.get("symbol")?.get()).ok()?, name);
            }
        }
    }
    Some(())
}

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

fn markets(market: Option<&str>) -> Result<&'static [&'static str], ()> {
    match market {
        Some("US") => Ok(&["US"]),
        Some("CN") => Ok(&["CN"]),
        None => Ok(&["CN", "US"]),
        _ => Err(()),
    }
}

#[derive(serde::Serialize)]
struct Watchlist {
    groups: Vec<Object>,
    names: IndexMap<String, String>,
}

fn load(
    db: &Connection,
    market: Option<&str>,
    scopes: &[&str],
    sources: &Sources,
) -> rusqlite::Result<Option<Watchlist>> {
    let workspace: Option<Value> = db
        .query_row(
            "SELECT value FROM settings WHERE key='workspace'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let data = match workspace {
        Some(cell) => json_bytes(cell).and_then(|raw| serde_json::from_slice(&raw).ok()),
        None => Some(Object::new()),
    };
    let Some(groups) = data.and_then(|w| groups(w, market)) else {
        return Ok(None);
    };
    let table = |name: &str| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name=?)",
            [name],
            |r| r.get::<_, bool>(0),
        )
    };
    let radar = table("radar_cache")?;
    let labels = table("scan_symbol_labels")?;
    let mut names: IndexMap<String, String> = IndexMap::new();
    for &scope in scopes {
        let Some([Some(catalog_source), Some(name_source)]) = sources.get(scope) else {
            return Ok(None);
        };
        let pattern = if scope == "US" { "US.*" } else { "S[HZ].*" };
        for (feature, source) in [("catalog", catalog_source), ("names", name_source)] {
            let (sql, params) = if source == "opend" && feature == "names" {
                (
                    "SELECT symbol,name FROM symbol_names WHERE symbol GLOB ?",
                    vec![pattern],
                )
            } else if source == "opend" && radar {
                let mut caches = db.prepare("SELECT payload FROM radar_cache WHERE key LIKE ?")?;
                for row in caches.query_map([format!("catalog:{scope}:%")], |r| r.get(0))? {
                    if catalog(&mut names, row?).is_none() {
                        return Ok(None);
                    }
                }
                continue;
            } else if labels {
                ("SELECT symbol,name FROM scan_symbol_labels WHERE source=? AND capability=? AND symbol GLOB ?",vec![source,feature,pattern])
            } else {
                continue;
            };
            let mut stmt = db.prepare(sql)?;
            for row in stmt.query_map(rusqlite::params_from_iter(params), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })? {
                let (symbol, name) = row?;
                names.insert(symbol, name);
            }
        }
    }
    Ok(Some(Watchlist { groups, names }))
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

#[derive(serde::Serialize)]
struct Target {
    symbol: String,
    name: String,
    groups: Vec<String>,
}

struct Selection<'a> {
    rows: IndexMap<String, Target>,
    market: Option<&'a str>,
    names: &'a IndexMap<String, String>,
}

impl Selection<'_> {
    fn in_market(&self, symbol: &str) -> bool {
        match self.market {
            Some("US") => symbol.starts_with("US."),
            Some("CN") => symbol.starts_with("SH.") || symbol.starts_with("SZ."),
            _ => true,
        }
    }

    fn add(&mut self, symbol: &str, group: Option<&str>) -> Result<(), Reply> {
        if !nas_market_storage::scan_scope::radar_symbol(symbol, true) {
            return Err(Reply::detail(422, &format!("标的代码无效：{symbol}")));
        }
        if !self.in_market(symbol) {
            return Ok(());
        }
        let target = self
            .rows
            .entry(symbol.to_owned())
            .or_insert_with(|| Target {
                symbol: symbol.to_owned(),
                name: self
                    .names
                    .get(symbol)
                    .cloned()
                    .unwrap_or_else(|| symbol.to_owned()),
                groups: Vec::new(),
            });
        if let Some(name) = group.filter(|s| !s.is_empty()) {
            if !target.groups.iter().any(|g| g == name) {
                target.groups.push(name.to_owned());
            }
        }
        Ok(())
    }
}

fn string_list(obj: &Object, key: &str) -> Option<Vec<String>> {
    match obj.get(key) {
        Some(raw) => serde_json::from_str(raw.get()).ok(),
        None => Some(Vec::new()),
    }
}

fn selection(watch: &Watchlist, body: &Object, market: Option<&str>) -> Option<Reply> {
    let kind: String = match body.get("kind") {
        Some(raw) => serde_json::from_str(raw.get()).ok()?,
        None => "all".into(),
    };
    let mut selected = Selection {
        rows: IndexMap::new(),
        market,
        names: &watch.names,
    };
    // Preserve JSON types and Python membership behavior on older, untyped workspace rows
    // by declining an unsupported shape before generating the response.
    if matches!(kind.as_str(), "all" | "groups" | "favorites") {
        let ids = if kind == "groups" {
            string_list(body, "groups")?
        } else {
            Vec::new()
        };
        for group in &watch.groups {
            let id: String = serde_json::from_str(group.get("id")?.get()).ok()?;
            if (kind == "groups" && !ids.contains(&id))
                || (kind == "favorites" && !id.ends_with(":radar-favorites"))
            {
                continue;
            }
            let symbols = string_list(group, "symbols")?;
            if !symbols.is_empty() {
                let name: String = serde_json::from_str(group.get("name")?.get()).ok()?;
                for symbol in symbols {
                    if let Err(e) = selected.add(&symbol, Some(&name)) {
                        return Some(e);
                    }
                }
            }
        }
    } else if kind == "symbols" {
        // Index names only for requested symbols. Each symbol's memberships stay
        // in workspace order, and repeated input symbols retain their first position.
        let mut membership: IndexMap<String, Vec<String>> = string_list(body, "symbols")?
            .into_iter()
            .map(|symbol| (symbol, Vec::new()))
            .collect();
        for group in &watch.groups {
            for member in string_list(group, "symbols")? {
                if let Some(names) = membership.get_mut(&member) {
                    let name: String = serde_json::from_str(group.get("name")?.get()).ok()?;
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        for (symbol, groups) in membership {
            if !selected.in_market(&symbol) {
                return Some(Reply::detail(
                    422,
                    &format!("所选代码不属于当前市场：{symbol}"),
                ));
            }
            if let Err(e) = selected.add(&symbol, None) {
                return Some(e);
            }
            if let Some(target) = selected.rows.get_mut(&symbol) {
                target.groups = groups;
            }
        }
    } else if kind == "members" {
        return None; // Board snapshots use the configured radar provider.
    } else {
        return Some(Reply::detail(422, "扫描范围无效"));
    }
    if selected.rows.is_empty() {
        return Some(Reply::detail(422, "扫描范围为空"));
    }
    if selected.rows.len() > 10_000 {
        return Some(Reply::detail(422, "扫描范围超过 10000"));
    }
    #[derive(serde::Serialize)]
    struct Preview<'a> {
        rows: Vec<Target>,
        total: usize,
        market: Option<&'a str>,
    }
    let total = selected.rows.len();
    let json = serde_json::to_string(&Preview {
        rows: selected.rows.into_values().collect(),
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
        .and_then(|watch| selection(&watch, body, market.as_deref())))
}
