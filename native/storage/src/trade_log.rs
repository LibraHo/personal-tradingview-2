//! Read a single snapshot of the existing broker operations journal.
use rusqlite::{
    types::{Value, ValueRef},
    Connection, OpenFlags, Result,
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
