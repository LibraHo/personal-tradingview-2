//! Durable strategy configuration, candle deduplication and the bounded event journal.
//! Broker execution grants are process-local and never enter this store.
use rusqlite::{params, types::Value, Connection, OpenFlags, Result, TransactionBehavior};
use std::{path::Path, time::Duration};

pub const LIST_IDS: &str = "SELECT id FROM strategies ORDER BY updated DESC";
pub const GET: &str = "SELECT * FROM strategies WHERE id=?";
pub const EVENTS: &str = "SELECT * FROM strategy_events WHERE strategy_id=? ORDER BY id DESC LIMIT 50";
pub const COUNT: &str = "SELECT COUNT(*) FROM strategies";
pub const COUNT_ACTIVE: &str = "SELECT COUNT(*) FROM strategies WHERE enabled AND id != ?";
pub const SAVE: &str = "INSERT INTO strategies VALUES(?,?,0,0,?,1,?)
      ON CONFLICT(id) DO UPDATE SET config=excluded.config,enabled=0,last_bar=0,status=excluded.status,revision=revision+1,updated=excluded.updated";
pub const START: &str = "UPDATE strategies SET enabled=?,last_bar=?,status=?,revision=revision+1,updated=? WHERE id=?";
pub const DELETE: &str = "DELETE FROM strategies WHERE id=?";
pub const DELETE_EVENTS: &str = "DELETE FROM strategy_events WHERE strategy_id=?";
pub const ADD_EVENT: &str = "INSERT INTO strategy_events(strategy_id,created,kind,message,detail) VALUES(?,?,?,?,?)";
pub const PRUNE: &str = "DELETE FROM strategy_events WHERE id NOT IN (SELECT id FROM strategy_events ORDER BY id DESC LIMIT 1000)";
pub const UPDATE_STATUS: &str = "UPDATE strategies SET status=? WHERE id=?";
pub const CLAIM: &str = "UPDATE strategies SET last_bar=? WHERE id=? AND enabled=1 AND last_bar<?";
pub const CLAIM_REVISION: &str = "UPDATE strategies SET last_bar=? WHERE id=? AND enabled=1 AND last_bar<? AND revision=?";

pub fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS strategies(id TEXT PRIMARY KEY,config TEXT,enabled INTEGER,last_bar INTEGER,status TEXT,revision INTEGER,updated REAL);
        CREATE TABLE IF NOT EXISTS strategy_events(id INTEGER PRIMARY KEY AUTOINCREMENT,strategy_id TEXT,created REAL,kind TEXT,message TEXT,detail TEXT)")?;
    Ok(())
}

pub fn save(
    db: &mut Connection,
    id: &str,
    config: &str,
    updated: &Value,
    new: bool,
) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if new
        && tx.query_row(COUNT, [], |r| {
            r.get::<_, usize>(0)
        })? >= 16
    {
        return Ok(false);
    }
    tx.execute(SAVE,
        params![id,config,"已保存 · 未监控",updated])?;
    tx.commit()?;
    Ok(true)
}

pub fn start(
    db: &mut Connection,
    id: &str,
    enabled: i64,
    baseline: &Value,
    updated: &Value,
) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if enabled != 0
        && tx.query_row(
            COUNT_ACTIVE,
            [id],
            |r| r.get::<_, usize>(0),
        )? >= 8
    {
        return Ok(false);
    }
    let status = if enabled != 0 {
        "监控中 · 仅记录信号"
    } else {
        "已暂停"
    };
    tx.execute(START,
        params![enabled,baseline,status,updated,id])?;
    tx.commit()?;
    Ok(true)
}

pub fn delete(db: &mut Connection, id: &str) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute(DELETE, [id])?;
    tx.execute(DELETE_EVENTS, [id])?;
    tx.commit()
}

pub struct Event<'a> {
    pub created: &'a Value,
    pub kind: &'a str,
    pub message: &'a str,
    pub detail: &'a str,
}

fn append(db: &Connection, id: &str, event: &Event<'_>) -> Result<()> {
    db.execute(
        ADD_EVENT,
        params![id, event.created, event.kind, event.message, event.detail],
    )?;
    db.execute(PRUNE, [])?;
    db.execute(
        UPDATE_STATUS,
        params![event.message, id],
    )?;
    Ok(())
}

pub fn event(db: &mut Connection, id: &str, event: Event<'_>) -> Result<()> {
    let tx = db.transaction()?;
    append(&tx, id, &event)?;
    tx.commit()
}

pub fn claim(
    db: &mut Connection,
    id: &str,
    bar: &Value,
    revision: Option<&Value>,
    missed: Option<Event<'_>>,
) -> Result<bool> {
    let tx = db.transaction()?;
    let count = match revision {
        Some(rev) => tx.execute(CLAIM_REVISION,params![bar,id,bar,rev])?,
        None => tx.execute(CLAIM,params![bar,id,bar])?,
    };
    if count > 0 {
        if let Some(event) = missed {
            append(&tx, id, &event)?;
        }
    }
    tx.commit()?;
    Ok(count > 0)
}

pub enum Query<'a> {
    Get(&'a str),
    Ids,
    Events(&'a str),
}

pub struct Records {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub fn records(db: &Connection, query: Query<'_>) -> Result<Records> {
    let (sql, id) = match query {
        Query::Get(id) => (GET, Some(id)),
        Query::Ids => (LIST_IDS, None),
        Query::Events(id) => (
            EVENTS,
            Some(id),
        ),
    };
    let mut statement = db.prepare(sql)?;
    let columns: Vec<_> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut cursor = statement.query(rusqlite::params_from_iter(id))?;
    let mut rows = Vec::new();
    while let Some(row) = cursor.next()? {
        let mut cells = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            cells.push(match row.get_ref(i)? {
                rusqlite::types::ValueRef::Text(_) => Value::Text(row.get(i)?),
                other => other.into(),
            });
        }
        rows.push(cells);
    }
    Ok(Records { columns, rows })
}
