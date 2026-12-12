//! Persist refresh checkpoints and exact coverage intervals under the full quote-series key.
use nas_market_storage::open_wal;
use rusqlite::{params, types::Value, OptionalExtension, Result};
use std::path::Path;

type Series = [String; 4];

pub fn state(
    path: &Path,
    [scope, symbol, period, mode]: &Series,
) -> Result<(bool, Value, Value, Value)> {
    let db = open_wal(path)?;
    // One statement observes the refresh receipt and the last bar at the same SQLite revision.
    db.query_row("SELECT s.rowid IS NOT NULL,s.requested_days,s.last_success,
        (SELECT max(time) FROM bars WHERE scope=?1 AND symbol=?2 AND period=?3 AND mode=?4)
        FROM (SELECT 1) LEFT JOIN cache_sync s ON s.scope=?1 AND s.symbol=?2 AND s.period=?3 AND s.mode=?4",
        params![scope,symbol,period,mode],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
}

pub fn save(
    path: &Path,
    [scope, symbol, period, mode]: &Series,
    days: i64,
    now: f64,
) -> Result<()> {
    open_wal(path)?.execute("INSERT INTO cache_sync(scope,symbol,period,mode,requested_days,last_success) VALUES(?,?,?,?,?,?)
        ON CONFLICT(scope,symbol,period,mode) DO UPDATE SET requested_days=MAX(requested_days,excluded.requested_days),
        last_success=excluded.last_success",params![scope,symbol,period,mode,days,now])?;
    Ok(())
}

pub fn remember(
    path: &Path,
    [scope, symbol, period, mode]: &Series,
    start: i64,
    end: i64,
    now: f64,
) -> Result<()> {
    open_wal(path)?.execute(
        "INSERT OR REPLACE INTO history_windows(scope,symbol,period,mode,start,end,checked)
        VALUES(?,?,?,?,?,?,?)",
        params![scope, symbol, period, mode, start, end, now],
    )?;
    Ok(())
}

pub fn covering_start(
    path: &Path,
    key: &Series,
    start: i64,
    end: i64,
    checked: f64,
) -> Result<Option<i64>> {
    covering_start_in(
        &open_wal(path)?,
        key.each_ref().map(String::as_str),
        start,
        end,
        checked,
    )
}

pub fn covering_start_in(
    db: &rusqlite::Connection,
    [scope, symbol, period, mode]: [&str; 4],
    start: i64,
    end: i64,
    checked: f64,
) -> Result<Option<i64>> {
    db.query_row(
        "SELECT start FROM history_windows WHERE scope=? AND symbol=? AND period=? AND mode=?
        AND start<=? AND end>=? AND checked>? ORDER BY start LIMIT 1",
        params![scope, symbol, period, mode, start, end, checked],
        |r| r.get(0),
    )
    .optional()
}

pub fn page_days(
    period: &str,
    us: bool,
    mode: &str,
    limit: i64,
    scan: bool,
    expansion: i64,
    available: i64,
) -> Option<i64> {
    let days = if scan {
        let sessions = match period {
            "1d" => limit as f64 * 1.5,
            "1w" => limit as f64 * 7.,
            "1mo" => limit as f64 * 31.,
            _ => {
                let minutes = period.strip_suffix('m')?.parse::<i64>().ok()?.max(1);
                let session = if !us {
                    240
                } else {
                    match mode {
                        "regular" => 390,
                        "extended" => 960,
                        _ => 1440,
                    }
                };
                limit as f64 / (session / minutes).max(1) as f64 * 7. / 5.
            }
        };
        sessions.ceil() as i64 + 2
    } else {
        match period {
            "1mo" => 1825,
            "1w" => 730,
            "1d" => 365,
            "1m" => 3,
            "5m" => 10,
            "15m" => 21,
            _ => 35,
        }
    };
    Some(days.saturating_mul(expansion).min(available.max(1)))
}
