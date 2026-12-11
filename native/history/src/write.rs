//! Atomic historical and live candle replacements, in provider delivery order.
use rusqlite::{params_from_iter, types::Value, Connection, OpenFlags, Result};
use std::{path::Path, time::Duration};

pub const UPSERT: &str = "INSERT INTO bars VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)
    ON CONFLICT(scope,symbol,period,mode,time) DO UPDATE SET
    open=excluded.open,high=excluded.high,low=excluded.low,close=excluded.close,
    volume=excluded.volume,turnover=excluded.turnover,extra_fields=excluded.extra_fields,origin=excluded.origin";

pub fn write(database: &Path, rows: &[[Value; 13]]) -> Result<()> {
    let mut db = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    db.busy_timeout(Duration::from_secs(5))?;
    let tx = db.transaction()?;
    {
        let mut stmt = tx.prepare(UPSERT)?;
        for row in rows {
            stmt.execute(params_from_iter(row))?;
        }
    }
    tx.commit()
}
