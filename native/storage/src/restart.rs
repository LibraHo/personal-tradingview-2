//! Read committed broker and strategy state before an operator-initiated restart.
use rusqlite::{Connection, OpenFlags};
use std::{path::Path, time::Duration};

#[derive(Debug, PartialEq)]
pub enum Status {
    Ready,
    Orders,
    Strategies,
    Unknown,
}

fn database(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(2))?;
    Ok(db)
}

fn inspect(root: &Path, legacy: impl Fn(&[u8], bool) -> Option<bool>) -> rusqlite::Result<Status> {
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
            let (data, text) = match row.get_ref(0)? {
                rusqlite::types::ValueRef::Text(bytes) => (bytes, true),
                rusqlite::types::ValueRef::Blob(bytes) => (bytes, false),
                _ => return Ok(Status::Unknown),
            };
            let waiting = match serde_json::from_slice(data) {
                Ok(serde_json::Value::Object(plan)) => {
                    plan.get("state").and_then(|s| s.as_str()) == Some("WAITING")
                }
                Ok(_) => return Ok(Status::Unknown),
                Err(_) => match legacy(data, text) {
                    Some(waiting) => waiting,
                    None => return Ok(Status::Unknown),
                },
            };
            if waiting {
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

pub fn status(root: &Path, legacy: impl Fn(&[u8], bool) -> Option<bool>) -> Status {
    inspect(root, legacy).unwrap_or(Status::Unknown)
}
