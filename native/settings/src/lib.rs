//! Persistence for public browser settings and versioned drawing workspaces.
pub mod analysis;
pub mod line_watch;
use rusqlite::{types::Value, Connection, Error, OptionalExtension};
use std::{path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Workspace,
    Theme,
    Templates,
    Depth,
}

pub fn key_kind(key: &str) -> Option<Key> {
    match key {
        "workspace" => Some(Key::Workspace),
        "theme" => Some(Key::Theme),
        "templates" => Some(Key::Templates),
        _ => {
            let symbol = key.strip_prefix("depth-US.")?.as_bytes();
            ((1..=12).contains(&symbol.len())
                && symbol[0].is_ascii_uppercase()
                && symbol
                    .iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'.'))
            .then_some(Key::Depth)
        }
    }
}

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
    // Returning the raw SQLite cell is infallible.
    Ok(
        match save_projected(
            database,
            key,
            payload,
            initialize,
            Ok::<_, std::convert::Infallible>,
        )? {
            Ok(cell) => cell,
            Err(never) => match never {},
        },
    )
}

/// Project the winning row in the write transaction. A compatibility decoder
/// can decline an old value before any write is committed.
pub fn save_projected<T, E>(
    database: &Path,
    key: &str,
    payload: &str,
    initialize: bool,
    project: impl FnOnce(Option<Value>) -> Result<T, E>,
) -> Result<Result<T, E>, Error> {
    let mut db = connect(database)?;
    let tx = db.transaction()?;
    let sql = if initialize {
        "INSERT OR IGNORE INTO settings(key,value) VALUES(?,?)"
    } else {
        "INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value"
    };
    tx.execute(sql, [key, payload])?;
    // Return the winner within the same transaction, including concurrent initializations.
    let result = project(value(&tx, key)?);
    if result.is_ok() {
        tx.commit()?;
    } else {
        tx.rollback()?;
    }
    Ok(result)
}

/// Workspace content and drawing revision are a single versioned record.
pub fn workspace<T, E>(
    path: &Path,
    write: bool,
    edit: impl FnOnce(Option<Value>, Option<Value>) -> Result<(T, Option<(String, String)>), E>,
) -> Result<Result<T, E>, Error> {
    let mut db = connect(path)?;
    let behavior = if write {
        rusqlite::TransactionBehavior::Immediate
    } else {
        rusqlite::TransactionBehavior::Deferred
    };
    let tx = db.transaction_with_behavior(behavior)?;
    let workspace = value(&tx, "workspace")?;
    let revision = value(&tx, "drawing_revision")?;
    let (response, update) = match edit(workspace, revision) {
        Err(err) => return Ok(Err(err)),
        Ok(result) => result,
    };
    if let Some((payload, revision)) = update {
        let mut put = tx.prepare_cached(
            "INSERT INTO settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        )?;
        put.execute(["workspace", &payload])?;
        put.execute(["drawing_revision", &revision])?;
        line_watch::sync(&tx, &payload)?;
    }
    tx.commit()?;
    Ok(Ok(response))
}

/// Import external watchlists into the latest workspace while preserving concurrent browser edits.
pub fn import_groups<T, E>(
    path: &Path,
    edit: impl FnOnce(Option<Value>) -> Result<(T, String), E>,
) -> Result<Result<T, E>, Error> {
    let mut db = connect(path)?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (result, payload) = match edit(value(&tx, "workspace")?) {
        Ok(edit) => edit,
        Err(error) => return Ok(Err(error)),
    };
    tx.execute("INSERT INTO settings VALUES('workspace',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [payload])?;
    tx.commit()?;
    Ok(Ok(result))
}
