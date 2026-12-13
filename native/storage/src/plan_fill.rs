//! Claim a form-generation request together with its provider configuration.
use crate::SqlValue;
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use std::{path::Path, time::Duration};

pub enum Claim {
    Legacy,
    Duplicate,
    Started([String; 4]),
}

fn connection(path: &Path, timeout: u64) -> Result<Connection> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_millis(timeout))?;
    Ok(db)
}

pub fn claim<E>(
    path: &Path,
    timeout: u64,
    market: &str,
    symbol: &str,
    id: &str,
    local_only: bool,
    server: impl FnOnce() -> std::result::Result<[String; 4], E>,
    now: impl FnOnce() -> std::result::Result<String, E>,
) -> Result<std::result::Result<Claim, E>> {
    let mut db = connection(path, timeout)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let settings = tx
        .query_row(
            "SELECT provider,url,token,agent FROM plan_fill_settings WHERE id=1",
            [],
            |row| {
                let mut values = [const { String::new() }; 4];
                for (i, value) in values.iter_mut().enumerate() {
                    let Ok(text) = row.get_ref(i)?.as_str() else {
                        return Ok(None);
                    };
                    *value = text.to_owned();
                }
                Ok(Some(values))
            },
        )
        .optional()?;
    let config = match settings {
        Some(None) => return Ok(Ok(Claim::Legacy)),
        Some(Some(values)) if matches!(values[0].as_str(),"openclaw"|"hermes"|"openai_agents"|"openwebui"|"agents"|"openai"|"deepseek"|"gemini"|"qwen"|"qwen_intl"|"minimax"|"minimax_intl"|"compatible"|"claude"|"messages") => values,
        Some(Some(values)) if values[0] == "local" => {
            ["local".into(), String::new(), String::new(), String::new()]
        }
        _ => match server() {
            Ok(values) => values,
            Err(e) => return Ok(Err(e)),
        },
    };
    // The direct listener must leave remote requests unclaimed for the gateway worker.
    if local_only && config[0] != "local" {
        return Ok(Ok(Claim::Legacy));
    }
    let started = match now() {
        Ok(t) => t,
        Err(e) => return Ok(Err(e)),
    };
    let count=tx.execute("INSERT OR IGNORE INTO plan_fill_runs (id,market,symbol,provider,started,status,error) VALUES(?,?,?,?,?,'running','')",
        params![id,market,symbol,&config[0],started])?;
    if count == 0 {
        return Ok(Ok(Claim::Duplicate));
    }
    tx.commit()?;
    Ok(Ok(Claim::Started(config)))
}

pub fn finish<E>(
    path: &Path,
    timeout: u64,
    id: &str,
    status: &str,
    provider: &str,
    error: &str,
    now: impl FnOnce() -> std::result::Result<String, E>,
) -> Result<std::result::Result<(), E>> {
    let mut db = connection(path, timeout)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let stamp = match now() {
        Ok(t) => t,
        Err(e) => return Ok(Err(e)),
    };
    tx.execute(
        "UPDATE plan_fill_runs SET status=?,provider=?,finished=?,error=? WHERE id=?",
        params![status, provider, stamp, error, id],
    )?;
    tx.commit()?;
    Ok(Ok(()))
}

pub struct History {
    pub names: Vec<String>,
    pub rows: Vec<Vec<SqlValue>>,
}

pub fn history(
    path: &Path,
    timeout: u64,
    market: &str,
    symbol: Option<&str>,
    id: Option<&str>,
) -> Result<Option<History>> {
    let db = connection(path, timeout)?;
    let mut args = vec![market];
    let mut query = String::from("SELECT * FROM plan_fill_runs WHERE market=?");
    for (condition, value) in [(" AND symbol=?", symbol), (" AND id=?", id)] {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            args.push(v);
            query.push_str(condition);
        }
    }
    query.push_str(" ORDER BY started DESC LIMIT 30");
    let mut statement = db.prepare(&query)?;
    let names: Vec<_> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut rows = statement.query(rusqlite::params_from_iter(args))?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let mut item = Vec::with_capacity(names.len());
        for i in 0..names.len() {
            let value = match row.get_ref(i)? {
                ValueRef::Text(bytes) => match std::str::from_utf8(bytes) {
                    Ok(s) => SqlValue::Text(s.to_owned()),
                    Err(_) => return Ok(None),
                },
                ValueRef::Null => SqlValue::Null,
                ValueRef::Integer(i) => SqlValue::Integer(i),
                ValueRef::Real(x) => SqlValue::Real(x),
                ValueRef::Blob(b) => SqlValue::Blob(b.to_vec()),
            };
            item.push(value);
        }
        result.push(item);
    }
    Ok(Some(History {
        names,
        rows: result,
    }))
}
