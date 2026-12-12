//! Read the broker's durable sync journal without constructing a broker client.
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Result};
use serde_json::{json, Value};

pub const CREATE_SYNC: &str = "CREATE TABLE IF NOT EXISTS ledger_broker_sync(
    provider TEXT PRIMARY KEY, state TEXT NOT NULL, message TEXT NOT NULL,
    last_success TEXT, range_start TEXT, range_end TEXT)";
pub const CREATE_ACCOUNTS: &str = "CREATE TABLE IF NOT EXISTS ledger_broker_accounts(
    provider TEXT NOT NULL, account TEXT NOT NULL, through TEXT, as_of TEXT NOT NULL,
    PRIMARY KEY(provider,account))";
pub const IMPORT_SYNC: &str = "INSERT OR IGNORE INTO ledger_broker_sync
    SELECT 'opend',state,message,last_success,range_start,range_end FROM ledger_opend_sync WHERE singleton=1";
pub const IMPORT_ACCOUNTS: &str = "INSERT OR IGNORE INTO ledger_broker_accounts
    SELECT 'opend',account,through,as_of FROM ledger_opend_accounts";
pub const INIT_SYNC: &str = "INSERT OR IGNORE INTO ledger_broker_sync(provider,state,message) VALUES(?,'idle','等待券商同步')";
pub const READ_RANGE: &str =
    "SELECT state,range_start,range_end FROM ledger_broker_sync WHERE provider=?";
pub const ENQUEUE: &str =
    "UPDATE ledger_broker_sync SET state='queued',message='等待同步',range_start=?,range_end=? WHERE provider=?";
pub const READ_SYNC: &str =
    "SELECT state,message,last_success FROM ledger_broker_sync WHERE provider=?";
pub const READ_ACCOUNTS: &str =
    "SELECT account,through,as_of FROM ledger_broker_accounts WHERE provider=? ORDER BY account";

pub const DISABLED: &str = "当前未启用券商账户归档";
pub const BAD_RANGE: &str = "请选择不超过 90 天、截至美东今天的完整起止日期";
pub const CONFLICT: &str = "已有同步任务，请等待完成后再补拉指定日期";
pub const WINDOW_DAYS: i64 = 90;

pub fn valid_bounds(start: Option<NaiveDate>, end: Option<NaiveDate>, today: NaiveDate) -> bool {
    match (start, end) {
        (None, None) => true,
        (Some(a), Some(b)) => a <= b && b <= today && (b - a).num_days() < WINDOW_DAYS,
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum QueueAction {
    Enqueue,
    Reuse,
    Conflict,
}

/// Compare inside the same immediate transaction that persists the range.
/// An automatic refresh can reuse a running backfill but cannot replace it.
pub fn queue_action(
    state: &str,
    current: (Option<&str>, Option<&str>),
    requested: (Option<&str>, Option<&str>),
) -> QueueAction {
    if !matches!(state, "queued" | "running") {
        QueueAction::Enqueue
    } else if requested.0.is_none() || current == requested {
        QueueAction::Reuse
    } else {
        QueueAction::Conflict
    }
}

fn has_table(db: &Connection, name: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )
}
pub fn initialized(db: &Connection, provider: &str) -> Result<bool> {
    Ok(has_table(db, "ledger_broker_sync")?
        && db
            .query_row(
                "SELECT 1 FROM ledger_broker_sync WHERE provider=?",
                [provider],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
}
/// A caller that needs to initialize the journal holds a write transaction.
pub fn read(db: &Connection, provider: &str, interval: u64) -> Result<Value> {
    if !initialized(db, provider)? {
        db.execute(CREATE_SYNC, [])?;
        db.execute(CREATE_ACCOUNTS, [])?;
        if provider == "opend" && has_table(db, "ledger_opend_sync")? {
            db.execute(IMPORT_SYNC, [])?;
            db.execute(IMPORT_ACCOUNTS, [])?;
        }
        db.execute(INIT_SYNC, [provider])?;
    }
    let (state, message, last): (String, String, Option<String>) =
        db.query_row(READ_SYNC, [provider], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    let mut accounts = Vec::new();
    let mut query = db.prepare(READ_ACCOUNTS)?;
    let mut rows = query.query([provider])?;
    while let Some(r) = rows.next()? {
        accounts.push(json!({"account":r.get::<_,String>(0)?, "through":r.get::<_,Option<String>>(1)?, "as_of":r.get::<_,String>(2)?}));
    }
    Ok(
        json!({"state":state, "message":message, "last_success":last, "provider":provider, "accounts":accounts, "interval_seconds":interval}),
    )
}
