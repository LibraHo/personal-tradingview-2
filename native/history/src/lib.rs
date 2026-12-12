//! Indexed reads shared by the market service and in-process scanner.
//! Reads use a read-only connection and statement snapshot. Writes use one transaction per batch.
pub mod coverage;
pub mod lifecycle;
mod write;
use rusqlite::{params, types::ValueRef, Connection, OpenFlags};
use std::{path::Path, time::Duration};
pub use write::{write, UPSERT};

#[cfg(feature = "sqlite-extension")]
pub use rusqlite::ffi;

pub use rusqlite::{types::Value, Error};

pub enum Window {
    Recent { since: i64, limit: i64 },
    Before { since: i64, before: i64, limit: i64 },
    Range { since: i64, through: i64 },
}

pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub fn read(
    database: &Path,
    scope: &str,
    symbol: &str,
    period: &str,
    mode: &str,
    window: Window,
) -> Result<Table, Error> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(5))?;
    read_window(&db, scope, symbol, period, mode, window)
}

/// Each completed SELECT releases its snapshot before the next symbol starts.
pub fn read_window(
    db: &Connection,
    scope: &str,
    symbol: &str,
    period: &str,
    mode: &str,
    window: Window,
) -> Result<Table, Error> {
    let sql=match window {
        Window::Recent{..}=>"SELECT * FROM bars WHERE scope=? AND symbol=? AND period=? AND mode=? AND time>=? ORDER BY time DESC LIMIT ?",
        Window::Before{..}=>"SELECT * FROM bars WHERE scope=? AND symbol=? AND period=? AND mode=? AND time>=? AND time<? ORDER BY time DESC LIMIT ?",
        Window::Range{..}=>"SELECT * FROM bars WHERE scope=? AND symbol=? AND period=? AND mode=? AND time>=? AND time<=? ORDER BY time",
    };
    let mut statement = db.prepare_cached(sql)?;
    let mut cursor = match window {
        Window::Recent { since, limit } => {
            statement.query(params![scope, symbol, period, mode, since, limit])?
        }
        Window::Before {
            since,
            before,
            limit,
        } => statement.query(params![scope, symbol, period, mode, since, before, limit])?,
        Window::Range { since, through } => {
            statement.query(params![scope, symbol, period, mode, since, through])?
        }
    };
    let mut rows = Vec::new();
    if let Some(first) = cursor.next()? {
        // SQLite may recompile SELECT * at the first step after a schema change.
        let count = first.as_ref().column_count();
        rows.push(cells(first, count)?);
        while let Some(row) = cursor.next()? {
            rows.push(cells(row, count)?);
        }
    }
    drop(cursor);
    let columns: Vec<_> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    if !matches!(window, Window::Range { .. }) {
        rows.reverse();
    }
    Ok(Table { columns, rows })
}

fn cells(row: &rusqlite::Row, count: usize) -> Result<Vec<Value>, Error> {
    let mut values = Vec::with_capacity(count);
    for i in 0..count {
        values.push(match row.get_ref(i)? {
            // get::<String> reports invalid UTF-8 rather than panicking.
            ValueRef::Text(_) => Value::Text(row.get(i)?),
            other => Value::from(other),
        });
    }
    Ok(values)
}
