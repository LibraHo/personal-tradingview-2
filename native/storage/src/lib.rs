//! SQLite connections and scan job journals shared by application entry points.
use rusqlite::{Connection, OpenFlags, Result};
use std::{path::Path, time::Duration};

pub mod archive_status;
pub mod chart_grid;
pub mod directory;
pub mod jobs;
pub mod scan_checkpoint;
pub mod monitor_clock;
pub mod opening;
pub mod radar;
pub mod monitor_notice;
pub mod monitor_schedule;
pub mod scan_submit;
pub mod scan_schedule;
pub mod scan_scope;
pub mod watchlists;
pub mod restart;
pub mod tencent;

/// Journal and ledger tables already exist. Respect the caller's journal mode
/// so concurrent first writes do not both attempt an exclusive mode change.
pub(crate) fn open_existing_writer(database: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

pub fn open_wal(database: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

/// A runner owns one connection while processing its job. A transaction never
/// spans a call. The API reader can independently observe each committed symbol.
#[derive(Default)]
pub struct JobSession {
    #[cfg(unix)]
    state: std::sync::Mutex<SessionState>,
}

#[cfg(unix)]
#[derive(Default)]
struct SessionState {
    live: Option<LiveConnection>,
    closed: bool,
}

impl JobSession {
    /// Use the runner's idle SQLite handle for a single read on the same file.
    /// A read must never create a database or change its journal mode.
    pub fn with_active<T>(
        &self,
        path: &Path,
        read: impl FnOnce(Option<&Connection>) -> Result<T>,
    ) -> Result<T> {
        #[cfg(unix)]
        {
            let identity = file_identity(path);
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(c) = state.live.as_ref()
                .filter(|c| c.path == path && Some(c.identity) == identity)
            {
                return read(Some(&c.db));
            }
        }
        read(None)
    }

    pub fn close(&self) {
        #[cfg(unix)]
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.live = None;
            state.closed = true;
        }
    }
}

#[cfg(unix)]
struct LiveConnection {
    path: std::path::PathBuf,
    identity: (u64, u64),
    db: Connection,
}

#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| (m.dev(), m.ino()))
}

pub fn with_job_connection<T>(
    path: &Path,
    session: Option<&JobSession>,
    action: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    #[cfg(unix)]
    if let Some(session) = session {
        let identity = file_identity(path);
        let mut state = session.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.closed {
            if let Some(id) = identity {
                if let Some(c) = state
                    .live
                    .as_mut()
                    .filter(|c| c.path == path && c.identity == id)
                {
                    return action(&mut c.db);
                }
                state.live = None;
                let c = state.live.insert(LiveConnection {
                    path: path.to_owned(),
                    identity: id,
                    db: open_wal(path)?,
                });
                return action(&mut c.db);
            }
            state.live = None;
        }
    }
    action(&mut open_wal(path)?)
}

pub mod strategies;

pub mod reports;
pub mod trade_log;

pub mod ledger;
pub mod ledger_instrument;
pub mod plan_conditions;
pub mod ledger_plans;
pub mod ledger_fills;
pub mod ledger_archive;
pub mod plan_fill;
pub mod plan_suggestions;
pub use rusqlite::types::Value as SqlValue;
pub mod review;
mod review_tokens;
pub mod review_write;

pub mod notification_message;
pub mod notification_profile;
pub mod notifications;
