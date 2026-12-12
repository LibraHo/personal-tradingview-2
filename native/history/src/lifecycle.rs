//! Market history schema upgrades, retention and coverage reporting.
use crate::{Table, Value};
use nas_market_storage::open_wal;
use rusqlite::{params, Connection, Result, TransactionBehavior};
use std::{collections::HashMap, path::Path};

fn columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut query = db.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = query.query_map([], |row| row.get(1))?;
    names.collect()
}

pub fn initialize(path: &Path) -> Result<()> {
    let mut db = open_wal(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for table in ["bars", "cache_sync", "history_windows"] {
        let names = columns(&tx, table)?;
        if !names.is_empty() && !names.iter().any(|name| name == "scope") {
            tx.execute_batch(&format!("ALTER TABLE {table} RENAME TO legacy_{table}"))?;
        }
    }
    tx.execute_batch(include_str!("schema.sql"))?;
    if !columns(&tx, "bars")?.iter().any(|name| name == "origin") {
        tx.execute_batch("ALTER TABLE bars ADD COLUMN origin TEXT")?;
    }
    tx.commit()
}

pub struct Cutoffs {
    pub browsed: f64,
    pub intraday: i64,
    pub cn_volume: i64,
    pub daily: i64,
    pub long: i64,
}

pub fn prune(path: &Path, oldest_revision: &str, cutoff: Cutoffs) -> Result<()> {
    let mut db = open_wal(path)?;
    let tx = db.transaction()?;
    for table in ["bars", "history_windows", "cache_sync"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE substr(scope,-10) GLOB '????-??-??' AND substr(scope,-10) < ?"),
            [oldest_revision],
        )?;
    }
    tx.execute(
        "DELETE FROM history_windows WHERE checked < ?",
        [cutoff.browsed],
    )?;
    tx.execute(
        "DELETE FROM bars WHERE period NOT IN ('1d','1w','1mo')
         AND NOT (period='240m' AND (symbol GLOB 'SH.*' OR symbol GLOB 'SZ.*'))
         AND time < ? AND (period NOT IN ('60m','120m') OR NOT (symbol GLOB 'SH.*' OR symbol GLOB 'SZ.*') OR time < ?)
         AND NOT EXISTS (SELECT 1 FROM history_windows w WHERE w.scope=bars.scope AND w.symbol=bars.symbol
                         AND w.period=bars.period AND w.mode=bars.mode AND bars.time BETWEEN w.start AND w.end)",
        params![cutoff.intraday, cutoff.cn_volume],
    )?;
    tx.execute(
        "DELETE FROM bars WHERE period IN ('1w','1mo') AND time < ?",
        [cutoff.long],
    )?;
    tx.execute(
        "DELETE FROM bars WHERE (period='1d' OR (period='240m' AND (symbol GLOB 'SH.*' OR symbol GLOB 'SZ.*'))) AND time < ?",
        [cutoff.daily],
    )?;
    tx.commit()
}

pub fn status(
    path: &Path,
    symbol: &str,
    scopes: &HashMap<String, String>,
    order: &[String],
) -> Result<(i64, Table)> {
    let mut db = open_wal(path)?;
    let tx = db.transaction()?;
    let total = tx.query_row("SELECT COUNT(*) FROM bars", [], |row| row.get(0))?;
    if order.is_empty() {
        return Ok((
            total,
            Table {
                columns: Vec::new(),
                rows: Vec::new(),
            },
        ));
    }
    let mut query = tx.prepare(
        "SELECT symbol,period,mode,COUNT(*) AS count,MIN(time) AS oldest,MAX(time) AS newest
         FROM bars WHERE scope=? AND symbol=? GROUP BY symbol,period,mode",
    )?;
    let columns: Vec<String> = query
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut rows = Vec::new();
    for scope in order {
        let mut cursor = query.query(params![scope, symbol])?;
        while let Some(row) = cursor.next()? {
            let values = crate::cells(row, columns.len())?;
            if matches!(&values[1], Value::Text(period) if scopes.get(period) == Some(scope)) {
                rows.push(values);
            }
        }
    }
    Ok((total, Table { columns, rows }))
}

/// On-disk size after the read transaction closes, including any remaining WAL.
pub fn database_bytes(database: &Path) -> std::io::Result<u64> {
    use std::{fs, io, path::PathBuf};
    let mut wal = database.as_os_str().to_owned();
    wal.push("-wal");
    let mut bytes = 0;
    for path in [database.to_path_buf(), PathBuf::from(wal)] {
        match fs::metadata(path) {
            Ok(info) => bytes += info.len(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(bytes)
}
