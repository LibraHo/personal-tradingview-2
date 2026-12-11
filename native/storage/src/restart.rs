//! Read committed broker and strategy state before an operator-initiated restart.
use rusqlite::{Connection, OpenFlags};
use std::{path::Path, time::Duration};

#[derive(Debug, PartialEq)]
pub enum Status {
    Ready,
    Orders,
    Strategies,
    Unknown,
    LegacyJson,
}

fn database(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(2))?;
    Ok(db)
}

fn inspect(root: &Path) -> rusqlite::Result<Status> {
    {
        let db = database(&root.join("trading.sqlite3"))?;
        let sending: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM operations WHERE state IN ('SENDING','UNKNOWN'))",
            [],
            |r| r.get(0),
        )?;
        let mut stmt = db.prepare("SELECT data FROM protection")?;
        let mut plans = stmt.query([])?;
        while let Some(row) = plans.next()? {
            let data = match row.get_ref(0)? {
                rusqlite::types::ValueRef::Text(s) | rusqlite::types::ValueRef::Blob(s) => s,
                _ => return Ok(Status::Unknown),
            };
            let Ok(serde_json::Value::Object(plan)) = serde_json::from_slice(data) else {
                return Ok(Status::LegacyJson);
            };
            if plan.get("state").and_then(|s| s.as_str()) == Some("WAITING") {
                return Ok(Status::Orders);
            }
        }
        if sending {
            return Ok(Status::Orders);
        }
    }
    let db = database(&root.join("strategies.sqlite3"))?;
    let enabled: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM strategies WHERE enabled=1)",
        [],
        |r| r.get(0),
    )?;
    Ok(if enabled {
        Status::Strategies
    } else {
        Status::Ready
    })
}

pub fn status(root: &Path) -> Status {
    inspect(root).unwrap_or(Status::Unknown)
}
