//! Atomic historical and live candle replacements, in provider delivery order.
use rusqlite::{params_from_iter, types::Value, Result};
use std::path::Path;

pub const UPSERT: &str = "INSERT INTO bars VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)
    ON CONFLICT(scope,symbol,period,mode,time) DO UPDATE SET
    open=excluded.open,high=excluded.high,low=excluded.low,close=excluded.close,
    volume=excluded.volume,turnover=excluded.turnover,extra_fields=excluded.extra_fields,origin=excluded.origin";

pub fn write(database: &Path, rows: &[[Value; 13]]) -> Result<()> {
    let mut db = nas_market_storage::open_wal(database)?;
    let tx = db.transaction()?;
    {
        let mut stmt = tx.prepare(UPSERT)?;
        for row in rows {
            stmt.execute(params_from_iter(row))?;
        }
    }
    tx.commit()
}
