//! Store one account's position snapshot and (for broker batches) its fill corrections
//! under a single writer lock. Cursor advancement belongs to the caller after commit.
use crate::{
    ledger::same_field,
    ledger_fills::{increment, load_snapshot, write, Failure, Outcome},
    review::{read_json, RuleResult},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::Duration,
};

// Only first imports qualify. Resolve the effective revision before filtering
// status, so a later pause never exposes an older active revision.
pub const MATCH_PLAN: &str = "
WITH candidates AS (
 SELECT p.id,p.value FROM ledger_plans p
 WHERE p.market='US' AND p.symbol=?1 AND ?2='stock' AND ?3 IN ('BUY','SELL')
 AND p.revision=(SELECT max(revision) FROM ledger_plans
   WHERE market=p.market AND id=p.id AND effective<=?4)
 AND json_extract(p.value,'$.status')='active'
 AND json_extract(p.value,'$.side')=?3
 LIMIT 2
)
SELECT id,value FROM candidates c WHERE (SELECT count(*) FROM candidates)=1
 AND NOT EXISTS (SELECT 1 FROM ledger_fills f WHERE market='US' AND symbol=?1
 AND alias_of IS NULL AND account<>?5 AND json_extract(f.value,'$.plan_id')=c.id)";

pub const RECEIPT: &str =
    "SELECT result FROM ledger_snapshot_receipts WHERE market=? AND account=? AND fingerprint=?";
pub const ACCOUNT: &str = "SELECT as_of,complete FROM ledger_accounts WHERE market=? AND account=?";
pub const POSITIONS: &str =
    "SELECT code,value FROM ledger_positions WHERE market=? AND account=? AND as_of=?";
pub const CLEAR: &str = "DELETE FROM ledger_positions WHERE market=? AND account=?";
pub const PUT_POSITION: &str = "INSERT OR REPLACE INTO ledger_positions VALUES(?,?,?,?,?,?)";
pub const PUT_ACCOUNT: &str = "INSERT OR REPLACE INTO ledger_accounts VALUES(?,?,?,?,?)";
pub const PUT_RECEIPT: &str = "INSERT INTO ledger_snapshot_receipts VALUES(?,?,?,?)";
pub const CANCEL: &str = "INSERT OR IGNORE INTO ledger_cancelled VALUES(?,?)";
pub const BROKER_FILL: &str =
    "SELECT value FROM ledger_fills WHERE market='US' AND account=? AND broker_id=?";

pub struct Snapshot<'a> {
    pub market: &'a str,
    pub account: &'a str,
    pub at: &'a str,
    pub complete: bool,
    pub source: &'a str,
    pub rows: &'a [(String, String, String)],
    pub fingerprint: Option<&'a str>,
}
fn equal(a: &Value, b: &Value) -> Option<bool> {
    match (a, b) {
        (Value::Object(left), Value::Object(right)) => {
            if left.len() != right.len() {
                return Some(false);
            }
            for (key, x) in left {
                let Some(y) = right.get(key) else {
                    return Some(false);
                };
                if !equal(x, y)? {
                    return Some(false);
                }
            }
            Some(true)
        }
        (Value::Array(left), Value::Array(right)) => {
            if left.len() != right.len() {
                return Some(false);
            }
            for (x, y) in left.iter().zip(right) {
                if !equal(x, y)? {
                    return Some(false);
                }
            }
            Some(true)
        }
        _ if a == b => Some(true),
        _ => same_field(a, b),
    }
}

fn save_positions<E>(
    db: &Connection,
    s: &Snapshot<'_>,
    encode: &impl Fn(&Value) -> Result<String, E>,
) -> Outcome<Value, E> {
    let (market, account, at) = (s.market, s.account, s.at);
    if let Some(fp) = s.fingerprint {
        let receipt = db
            .query_row(RECEIPT, [market, account, fp], |r| {
                Ok(read_json(r.get_ref(0)?))
            })
            .optional()?;
        if let Some(receipt) = receipt {
            let mut v = receipt.ok_or(Failure::Legacy)?;
            if !v.is_object() {
                return Err(Failure::Legacy);
            }
            v["status"] = "already_imported".into();
            return Ok(v);
        }
    }
    let previous = db
        .query_row(ACCOUNT, [market, account], |r| {
            Ok(r.get_ref(0)?
                .as_str()
                .ok()
                .zip(r.get_ref(1)?.as_i64().ok())
                .map(|(t, c)| (t.to_owned(), c != 0)))
        })
        .optional()?;
    let previous = match previous {
        Some(record) => Some(record.ok_or(Failure::Legacy)?),
        None => None,
    };
    if let Some((stamp, _)) = &previous {
        if stamp.as_str() > at {
            if s.fingerprint.is_none() {
                return Ok(json!({"status":"older_snapshot","as_of":stamp}));
            }
            return Err(Failure::Rule(
                409,
                "该账户已有更新的持仓记录，请核对截图时间",
            ));
        }
    }
    let same = previous.as_ref().is_some_and(|(stamp, _)| stamp == at);
    let was_complete = previous.as_ref().is_some_and(|(_, complete)| *complete);
    if same {
        let mut select = db.prepare(POSITIONS)?;
        let mut records = select.query([market, account, at])?;
        let mut known = HashMap::new();
        while let Some(row) = records.next()? {
            let code = row
                .get_ref(0)?
                .as_str()
                .ok()
                .ok_or(Failure::Legacy)?
                .to_owned();
            known.insert(code, read_json(row.get_ref(1)?).ok_or(Failure::Legacy)?);
        }
        let mut present = HashSet::new();
        for (code, _, raw) in s.rows {
            present.insert(code);
            let record: Value = serde_json::from_str(raw).map_err(|_| Failure::Legacy)?;
            let conflict = match known.get(code) {
                Some(prev) => !equal(prev, &record).ok_or(Failure::Legacy)?,
                None => was_complete && record["qty"].as_f64().ok_or(Failure::Legacy)? != 0.0,
            };
            if conflict {
                return Err(Failure::Rule(409, "相同时间的持仓记录存在差异，请核对"));
            }
        }
        if s.complete {
            for (code, record) in &known {
                if !present.contains(code) && record["qty"].as_f64().ok_or(Failure::Legacy)? != 0.0
                {
                    return Err(Failure::Rule(409, "同一时刻的完整与局部记录不一致"));
                }
            }
        }
    }
    if s.complete {
        db.execute(CLEAR, [market, account])?;
    }
    {
        let mut put = db.prepare(PUT_POSITION)?;
        for (code, symbol, raw) in s.rows {
            put.execute(params![market, account, code, symbol, at, raw])?;
        }
    }
    let complete = s.complete || (same && was_complete);
    db.execute(
        PUT_ACCOUNT,
        params![market, account, at, complete, s.source],
    )?;
    let result =
        json!({"status":"ok","account":account,"as_of":at,"complete":complete,"rows":s.rows.len()});
    if let Some(fp) = s.fingerprint {
        db.execute(
            PUT_RECEIPT,
            params![
                market,
                account,
                fp,
                encode(&result).map_err(Failure::Codec)?
            ],
        )?;
    }
    Ok(result)
}

pub struct Execution<F> {
    pub id: String,
    pub status: String,
    pub fields: F,
}

fn archive<E, F: FnOnce() -> Result<String, E>>(
    db: &Connection,
    s: &Snapshot<'_>,
    items: impl Iterator<Item = Result<Execution<F>, E>>,
    new_id: &mut impl FnMut() -> Result<String, E>,
    encode: &impl Fn(&Value) -> Result<String, E>,
) -> Outcome<Value, E> {
    let positions = save_positions(db, s, encode)?;
    if s.fingerprint.is_some() {
        return Ok(positions);
    }
    let mut inserted = 0usize;
    let mut updated = 0usize;
    let mut unchanged = 0usize;
    for item in items {
        let Execution { id, status, fields } = item.map_err(Failure::Codec)?;
        let cancelled = status == "CANCELLED";
        if cancelled {
            db.execute(CANCEL, [s.account, &id])?;
        } else if db
            .query_row(crate::ledger_fills::CANCELLED, [s.account, &id], |_| Ok(()))
            .optional()?
            .is_some()
        {
            unchanged += 1;
            continue;
        }
        let prior = db
            .query_row(BROKER_FILL, [s.account, &id], |r| {
                Ok(read_json(r.get_ref(0)?))
            })
            .optional()?;
        let Some(prior) = prior else {
            if cancelled {
                unchanged += 1;
                continue;
            }
            let mut fill: Value = serde_json::from_str(&fields().map_err(Failure::Codec)?)
                .map_err(|_| Failure::Legacy)?;
            if !fill.is_object() {
                return Err(Failure::Legacy);
            }
            fill["id"] = new_id().map_err(Failure::Codec)?.into();
            fill["market"] = "US".into();
            fill["account"] = s.account.into();
            fill["broker_id"] = id.into();
            fill["source"] = s.source.into();
            fill["broker_status"] = "OK".into();
            fill["revision"] = 1.into();
            fill["plan_id"] = Value::Null;
            fill["plan_snapshot"] = Value::Null;
            fill["review"] = Value::Null;
            if status == "OK" {
                let found = db
                    .query_row(
                        MATCH_PLAN,
                        params![
                            fill["symbol"].as_str(),
                            fill["kind"].as_str(),
                            fill["side"].as_str(),
                            fill["at"].as_str(),
                            s.account
                        ],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .optional()?;
                if let Some((plan, record)) = found {
                    fill["plan_id"] = plan.into();
                    fill["plan_snapshot"] =
                        serde_json::from_str(&record).map_err(|_| Failure::Legacy)?;
                }
            }
            write(db, &fill, encode)?;
            if status != "OK" {
                fill["broker_status"] = status.into();
                write(db, &fill, encode)?;
            }
            inserted += 1;
            continue;
        };
        let prior = prior.ok_or(Failure::Legacy)?;
        if !cancelled
            && prior.get("broker_status").ok_or(Failure::Legacy)? == "CHANGED"
            && status == "OK"
        {
            unchanged += 1;
            continue;
        }
        let mut fill = prior.clone();
        if !fill.is_object() {
            return Err(Failure::Legacy);
        }
        if !cancelled {
            let fields: Value = serde_json::from_str(&fields().map_err(Failure::Codec)?)
                .map_err(|_| Failure::Legacy)?;
            fill.as_object_mut()
                .unwrap()
                .extend(fields.as_object().ok_or(Failure::Legacy)?.clone());
        }
        fill["broker_status"] = status.into();
        fill["source"] = s.source.into();
        if equal(&prior, &fill).ok_or(Failure::Legacy)? {
            unchanged += 1;
            continue;
        }
        match prior.get("plan_id") {
            Some(Value::String(plan)) if !plan.is_empty() => {
                match load_snapshot(db, s.market, &prior["plan_id"], &fill) {
                    Ok(snapshot) => fill["plan_snapshot"] = snapshot,
                    Err(Failure::Rule(..)) => {
                        fill["plan_id"] = Value::Null;
                        fill["plan_snapshot"] = Value::Null;
                    }
                    Err(e) => return Err(e),
                }
            }
            Some(Value::Null) | Some(Value::String(_)) => (),
            _ => return Err(Failure::Legacy),
        }
        increment(&mut fill)?;
        write(db, &fill, encode)?;
        updated += 1;
    }
    Ok(
        json!({"inserted":inserted,"updated":updated,"unchanged":unchanged,"positions":positions,"status":"ok"}),
    )
}

pub fn save<E, F: FnOnce() -> Result<String, E>>(
    path: &Path,
    s: Snapshot<'_>,
    timeout: u64,
    items: impl Iterator<Item = Result<Execution<F>, E>>,
    mut new_id: impl FnMut() -> Result<String, E>,
    encode: impl Fn(&Value) -> Result<String, E>,
) -> rusqlite::Result<Result<RuleResult, E>> {
    let mut db = crate::open_existing_writer(path)?;
    db.busy_timeout(Duration::from_millis(timeout))?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    Ok(Ok(match archive(&tx, &s, items, &mut new_id, &encode) {
        Ok(result) => {
            tx.commit()?;
            RuleResult::Saved(result)
        }
        Err(Failure::Rule(code, msg)) => RuleResult::Invalid(code, msg),
        Err(Failure::Legacy) => RuleResult::Legacy,
        Err(Failure::Sql(e)) => return Err(e),
        Err(Failure::Codec(e)) => return Ok(Err(e)),
    }))
}
