//! Durable market-analysis reports shared by the NAS chart and the authenticated gateway.
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Result};
use std::{path::Path, time::Duration};

pub const TABLE: &str = "CREATE TABLE IF NOT EXISTS chart_reports (
    seq INTEGER PRIMARY KEY, owner TEXT NOT NULL, job_id TEXT UNIQUE NOT NULL,
    symbol TEXT NOT NULL, period TEXT NOT NULL, mode TEXT NOT NULL,
    started TEXT NOT NULL, completed TEXT NOT NULL, report TEXT NOT NULL)";
pub const INDEX: &str = "CREATE INDEX IF NOT EXISTS chart_reports_owner ON chart_reports(owner, seq DESC)";
pub const INSERT: &str = "INSERT INTO chart_reports(owner,job_id,symbol,period,mode,started,completed,report)
    VALUES(?,?,?,?,?,?,?,?)";
pub const PAGE: &str = "SELECT seq,job_id AS id,symbol,period,mode,started,completed FROM chart_reports
    WHERE owner=? AND seq<? ORDER BY seq DESC LIMIT 31";
pub const GET: &str = "SELECT report FROM chart_reports WHERE owner=? AND job_id=?";

pub struct ReportRow {
    pub seq: i64,
    pub fields: [String; 6],
}

pub fn open(path: &Path, market: bool) -> Result<Connection> {
    let db = if market {
        super::open_wal(path)?
    } else {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::from_secs(10))?;
        db
    };
    db.execute(TABLE, [])?;
    db.execute(INDEX, [])?;
    Ok(db)
}

pub fn save(db: &Connection, fields: [&str; 8]) -> Result<()> {
    db.execute(INSERT, fields)?;
    Ok(())
}

pub fn page(db: &Connection, owner: &str, before: i64) -> Result<(Vec<ReportRow>, Option<i64>)> {
    let mut statement = db.prepare(PAGE)?;
    let rows = statement.query_map(params![owner, before], |r| {
        Ok(ReportRow {
            seq: r.get(0)?,
            fields: [
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ],
        })
    })?;
    let mut hits = rows.collect::<Result<Vec<_>>>()?;
    let next = if hits.len() > 30 {
        hits.truncate(30);
        Some(hits[29].seq)
    } else {
        None
    };
    Ok((hits, next))
}

pub fn get(db: &Connection, owner: &str, job: &str) -> Result<Option<String>> {
    db.query_row(
        GET,
        params![owner, job],
        |r| r.get(0),
    )
    .optional()
}
