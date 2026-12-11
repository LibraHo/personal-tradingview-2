//! Persistence for the public browser settings. Workspace revisions use their own transaction.
use rusqlite::{types::Value, Connection, Error, OptionalExtension};
use std::{path::Path, time::Duration};

fn connect(database: &Path) -> Result<Connection, Error> {
    let db = Connection::open(database)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

fn value(db: &Connection, key: &str) -> Result<Option<Value>, Error> {
    db.query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
        r.get(0)
    })
    .optional()
}

pub fn read(database: &Path, key: &str) -> Result<Option<Value>, Error> {
    value(&connect(database)?, key)
}

pub fn save(
    database: &Path,
    key: &str,
    payload: &str,
    initialize: bool,
) -> Result<Option<Value>, Error> {
    let mut db = connect(database)?;
    let tx = db.transaction()?;
    let sql = if initialize {
        "INSERT OR IGNORE INTO settings(key,value) VALUES(?,?)"
    } else {
        "INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value"
    };
    tx.execute(sql, [key, payload])?;
    // Return the winner within the same transaction, including concurrent initializations.
    let result = value(&tx, key)?;
    tx.commit()?;
    Ok(result)
}
