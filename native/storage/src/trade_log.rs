//! Durable operations journal shared with V1. Broker calls run outside its transactions.
use rusqlite::{
    params,
    types::{Value, ValueRef},
    Connection, OpenFlags, OptionalExtension, Result, TransactionBehavior,
};
use std::{path::Path, time::Duration};

pub struct Records {
    pub names: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub fn read(path: &Path, id: Option<&str>) -> Result<Records> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(5))?;
    let sql = if id.is_some() {
        "SELECT * FROM operations WHERE id=?"
    } else {
        "SELECT * FROM operations ORDER BY (state IN ('UNKNOWN','SENDING')) DESC, created DESC LIMIT 100"
    };
    let mut statement = db.prepare(sql)?;
    let names: Vec<_> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut query = statement.query(rusqlite::params_from_iter(id))?;
    let mut rows = Vec::new();
    while let Some(row) = query.next()? {
        let mut values = Vec::with_capacity(names.len());
        for i in 0..names.len() {
            let value = match row.get_ref(i)? {
                ValueRef::Text(_) => Value::Text(row.get::<_, String>(i)?),
                other => other.into(),
            };
            values.push(value);
        }
        rows.push(values);
    }
    Ok(Records { names, rows })
}

fn writer(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    Ok(db)
}

pub fn initialize(path: &Path, source: &str) -> Result<Option<&'static str>> {
    let mut db = writer(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let legacy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='operations')",
        [],
        |row| row.get(0),
    )?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS broker_identity (singleton INTEGER PRIMARY KEY CHECK(singleton=1), source TEXT NOT NULL)")?;
    let identity: Option<String> = tx
        .query_row(
            "SELECT source FROM broker_identity WHERE singleton=1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match identity {
        None if legacy && source != "opend" => {
            return Ok(Some("旧交易数据库属于 OpenD，其他券商需要独立的数据库"))
        }
        Some(previous) if previous != source => return Ok(Some("交易数据库属于另一券商")),
        None => {
            tx.execute("INSERT INTO broker_identity VALUES(1,?)", [source])?;
        }
        _ => {}
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS operations (id TEXT PRIMARY KEY, owner TEXT, kind TEXT, payload TEXT, state TEXT, result TEXT, created REAL);
        CREATE TABLE IF NOT EXISTS preferences (key TEXT PRIMARY KEY, value TEXT);
        UPDATE operations SET state='UNKNOWN' WHERE state='SENDING'")?;
    tx.commit()?;
    Ok(None)
}

fn pending(db: &Connection) -> Result<Vec<Value>> {
    let mut stmt =
        db.prepare("SELECT payload FROM operations WHERE state IN ('UNKNOWN','SENDING')")?;
    let rows = stmt.query_map([], |r| match r.get_ref(0)? {
        ValueRef::Text(_) => Ok(Value::Text(r.get(0)?)),
        other => Ok(other.into()),
    })?;
    rows.collect()
}

pub fn pending_payloads(path: &Path) -> Result<Vec<Value>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_secs(5))?;
    pending(&db)
}

pub struct Reservation<'a> {
    pub id: &'a str,
    pub owner: &'a str,
    pub kind: &'a str,
    pub payload: &'a str,
    pub created: f64,
    pub protection: Option<&'a str>,
}

// A failed scope check, a failed protection write, or an unwinding callback rolls
// back the entire reservation. A concurrent duplicate never obtains dispatch rights.
pub fn reserve<E>(
    path: &Path,
    op: Reservation<'_>,
    check: impl FnOnce(Vec<Value>) -> std::result::Result<(), E>,
) -> Result<std::result::Result<bool, E>> {
    let mut db = writer(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM operations WHERE id=?)",
        [op.id],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(Ok(false));
    }
    if let Err(error) = check(pending(&tx)?) {
        return Ok(Err(error));
    }
    tx.execute("INSERT INTO operations (id,owner,kind,payload,state,result,created) VALUES (?,?,?,?,'SENDING',NULL,?)",
               params![op.id,op.owner,op.kind,op.payload,op.created])?;
    if let Some(data) = op.protection {
        tx.execute(
            "INSERT OR REPLACE INTO protection VALUES (?,?)",
            params![op.id, data],
        )?;
    }
    tx.commit()?;
    Ok(Ok(true))
}

pub fn settle(path: &Path, id: &str, state: &str, result: Option<&str>) -> Result<()> {
    let db = writer(path)?;
    if let Some(json) = result {
        db.execute(
            "UPDATE operations SET state=?,result=? WHERE id=? AND state IN ('SENDING','UNKNOWN')",
            params![state, json, id],
        )?;
    } else {
        db.execute(
            "UPDATE operations SET state=? WHERE id=? AND state='UNKNOWN'",
            params![state, id],
        )?;
    }
    Ok(())
}
