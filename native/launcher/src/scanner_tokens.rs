//! Scoped API credentials. Only the digest is persisted.
use crate::{http_reply::Reply, legacy_json::stored};
use indexmap::IndexMap;
use nas_market_trading::scopes;
use rusqlite::{params, types::Value, Connection};
use serde::Serialize;
use serde_json::value::RawValue;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn list(db: &Connection) -> rusqlite::Result<Option<Reply>> {
    // This contract exposes the stored scopes text. The HTTPS management
    // inventory has a separate representation for the operator UI.
    #[derive(Serialize)]
    struct Token {
        id: String,
        name: String,
        scopes: String,
        created: f64,
        revoked: i64,
    }
    let mut stmt = db.prepare("SELECT id,name,scopes,created,revoked FROM scan_tokens")?;
    let rows = stmt.query_map([], |r| {
        Ok(Token {
            id: r.get(0)?,
            name: r.get(1)?,
            scopes: r.get(2)?,
            created: r.get(3)?,
            revoked: r.get(4)?,
        })
    })?;
    let mut items = Vec::new();
    for row in rows {
        let row = row?;
        if !row.created.is_finite() {
            return Ok(None);
        }
        items.push(row);
    }
    #[derive(Serialize)]
    struct Inventory {
        items: Vec<Token>,
    }
    Ok(serde_json::to_string(&Inventory { items })
        .ok()
        .and_then(|s| stored(Value::Text(s), false))
        .map(|json| Reply { code: 200, json }))
}

pub fn issue(
    db: &Connection,
    body: &IndexMap<String, Box<RawValue>>,
) -> rusqlite::Result<Option<Reply>> {
    let name: String = match body.get("name") {
        Some(raw) => match serde_json::from_str::<String>(raw.get()) {
            Ok(s) => s.chars().take(100).collect(),
            Err(_) => return Ok(None), // Preserve Python str() for old non-string names.
        },
        None => "API".into(),
    };
    let requested = body.get("scopes").map_or_else(
        || Some(vec!["read".into()]),
        |raw| serde_json::from_str::<Vec<String>>(raw.get()).ok(),
    );
    let Some(requested) = requested
        .filter(|s| !s.is_empty() && s.iter().all(|v| scopes::ALLOWED.contains(&v.as_str())))
    else {
        return Ok(Some(Reply::detail(422, "权限无效")));
    };
    let mut grants = Vec::new();
    for item in requested {
        if !grants.contains(&item) {
            grants.push(item);
        }
    }
    // All allowed scope names are ASCII identifiers.
    let encoded = format!(
        "[{}]",
        grants
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let (id, token, digest) = scopes::issue().map_err(|_| rusqlite::Error::InvalidQuery)?;
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    #[derive(Serialize)]
    struct Issued<'a> {
        id: &'a str,
        token: &'a str,
        scopes: &'a [String],
    }
    let json = serde_json::to_string(&Issued {
        id: &id,
        token: &token,
        scopes: &grants,
    })
    .expect("string token fields");
    db.execute(
        "INSERT INTO scan_tokens VALUES(?,?,?,?,?,0)",
        params![id, digest, name, encoded, created],
    )?;
    Ok(Some(Reply { code: 200, json }))
}
