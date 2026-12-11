//! A scan job's latest full checkpoint, compact progress and ordered result journal.

use rusqlite::{
    params,
    types::{Value, ValueRef},
    Connection, OptionalExtension, Result, Row, TransactionBehavior,
};

pub struct Checkpoint {
    pub job: Value,
    pub progress: Value,
    pub pending: Vec<Value>,
}

fn payload(row: &Row<'_>, index: usize) -> Result<Value> {
    Ok(match row.get_ref(index)? {
        ValueRef::Text(_) => Value::Text(row.get(index)?),
        other => other.into(),
    })
}

pub fn read(conn: &mut Connection, id: &str) -> Result<Option<Checkpoint>> {
    let tx = conn.transaction()?;
    let found = tx
        .query_row(
            "SELECT j.payload,h.payload FROM scan_jobs j
         LEFT JOIN scan_job_history h ON h.id=j.id WHERE j.id=?",
            [id],
            |r| Ok((payload(r, 0)?, payload(r, 1)?)),
        )
        .optional()?;
    let Some((job, progress)) = found else {
        return Ok(None);
    };
    let mut stmt = tx
        .prepare("SELECT payload FROM scan_job_pending_results WHERE job_id=? ORDER BY position")?;
    let pending = stmt
        .query_map([id], |r| payload(r, 0))?
        .collect::<Result<_>>()?;
    Ok(Some(Checkpoint {
        job,
        progress,
        pending,
    }))
}

pub fn save_progress(
    db: &mut Connection,
    id: &str,
    monitor: Option<&str>,
    progress: &str,
    result: Option<(i64, &str)>,
) -> Result<()> {
    let behavior = if monitor.is_some() {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db.transaction_with_behavior(behavior)?;
    if let Some(monitor) = monitor {
        let deleted = tx
            .query_row(
                "SELECT 1 FROM scan_deleted_monitors WHERE id=?",
                [monitor],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if deleted {
            return Ok(());
        }
    }
    if let Some((position, payload)) = result {
        tx.execute(
            "INSERT INTO scan_job_pending_results VALUES(?,?,?)",
            params![id, position, payload],
        )?;
    }
    tx.execute(
        "UPDATE scan_job_history SET payload=json_patch(payload,?) WHERE id=? AND status='running'",
        params![progress, id],
    )?;
    tx.commit()
}
