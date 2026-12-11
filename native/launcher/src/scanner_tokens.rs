//! Scoped API credentials. Only the digest is persisted.
use crate::{http_reply::Reply, legacy_json::stored};
use indexmap::IndexMap;
use nas_market_trading::scopes;
use rusqlite::{params, types::Value, Connection};
use serde::Serialize;
use serde_json::value::RawValue;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn list(db: &Connection, operator: bool) -> rusqlite::Result<Option<Reply>> {
    #[derive(Serialize)]
    struct Token {
        id: String,
        name: String,
        scopes: Box<RawValue>,
        created: f64,
        revoked: i64,
    }
    let columns = "SELECT id,name,scopes,created,revoked FROM scan_tokens";
    let sql = if operator {
        format!("{columns} ORDER BY created DESC")
    } else {
        columns.to_owned()
    };
    let mut stmt = db.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut items = Vec::new();
    while let Some(record) = rows.next()? {
        let scope_cell: Value = record.get(2)?;
        let encoded = if operator {
            stored(scope_cell, true)
        } else if let Value::Text(s) = scope_cell {
            serde_json::to_string(&s).ok()
        } else {
            None
        };
        let Some(scopes) = encoded.and_then(|v| RawValue::from_string(v).ok()) else {
            return Ok(None);
        };
        let row = Token {
            id: record.get(0)?,
            name: record.get(1)?,
            scopes,
            created: record.get(3)?,
            revoked: record.get(4)?,
        };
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
