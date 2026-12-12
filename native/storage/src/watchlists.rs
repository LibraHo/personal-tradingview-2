//! Scanner watch groups and cached display names, in V1 provider and insertion order.
use indexmap::IndexMap;
use rusqlite::{types::Value, Connection, OptionalExtension};
use serde_json::value::{to_raw_value, RawValue};
use std::collections::HashMap;

pub type Sources = HashMap<String, [Option<String>; 2]>;
pub type Object = IndexMap<String, Box<RawValue>>;

pub fn groups(workspace: Object, market: Option<&str>) -> Option<Vec<Object>> {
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

pub fn json_bytes(cell: Value) -> Option<Vec<u8>> {
    match cell {
        Value::Text(s) => Some(s.into_bytes()),
        Value::Blob(bytes) => Some(bytes),
        _ => None,
    }
}

pub fn markets(market: Option<&str>) -> Result<&'static [&'static str], ()> {
    match market {
        Some("US") => Ok(&["US"]),
        Some("CN") => Ok(&["CN"]),
        None => Ok(&["CN", "US"]),
        _ => Err(()),
    }
}

#[derive(serde::Serialize)]
pub struct Watchlist {
    pub groups: Vec<Object>,
    pub names: IndexMap<String, String>,
}

pub fn load(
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

#[derive(serde::Serialize)]
pub struct Target {
    pub symbol: String,
    pub name: String,
    pub groups: Vec<String>,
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

    fn add(&mut self, symbol: &str, group: Option<&str>) -> Result<(), String> {
        if !crate::scan_scope::radar_symbol(symbol, true) {
            return Err(format!("标的代码无效：{symbol}"));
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

pub fn selection(
    watch: &Watchlist,
    body: &Object,
    market: Option<&str>,
) -> Option<Result<Vec<Target>, String>> {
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
                        return Some(Err(e));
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
                return Some(Err(format!("所选代码不属于当前市场：{symbol}")));
            }
            if let Err(e) = selected.add(&symbol, None) {
                return Some(Err(e));
            }
            if let Some(target) = selected.rows.get_mut(&symbol) {
                target.groups = groups;
            }
        }
    } else if kind == "members" {
        return None; // Board snapshots use the configured radar provider.
    } else {
        return Some(Err("扫描范围无效".into()));
    }
    Some(Ok(selected.rows.into_values().collect()))
}

pub fn read_path(
    path: &std::path::Path,
    market: Option<&str>,
    sources: &Sources,
) -> rusqlite::Result<Option<Watchlist>> {
    let Ok(scopes) = markets(market) else {
        return Ok(None);
    };
    let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    let result = load(&tx, market, scopes, sources)?;
    tx.commit()?;
    Ok(result)
}

impl Watchlist {
    pub fn json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    /// Monitor snapshots pin group membership, but still use current display names.
    pub fn resolve(
        &mut self,
        scope: &str,
        frozen: Option<&str>,
        market: Option<&str>,
    ) -> Option<Result<Vec<Target>, String>> {
        let body = serde_json::from_str(scope).ok()?;
        if let Some(raw) = frozen {
            self.groups = serde_json::from_str(raw).ok()?;
        }
        selection(self, &body, market)
    }
}
