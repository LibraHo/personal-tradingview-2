//! Plan revisions and request receipts are committed under the same SQLite writer lock.
use crate::{ledger::plan, review::RuleResult};
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use serde_json::{json, Value};
use std::path::Path;

fn read_plan(db: &Connection, market: &str, id: &str) -> Result<RuleResult> {
    Ok(match plan(db, market, id)? {
        Some(Value::Null) => RuleResult::Invalid(404, "计划不存在"),
        Some(record) => RuleResult::Saved(record),
        None => RuleResult::Legacy,
    })
}

pub fn delete(path: &Path, market: &str, id: &str) -> Result<RuleResult> {
    let mut db = crate::open_wal(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = read_plan(&tx, market, id)?;
    if !matches!(found, RuleResult::Saved(_)) {
        return Ok(found);
    }
    let exists = |sql| tx.query_row(sql, [market, id], |_| Ok(())).optional();
    if exists("SELECT 1 FROM ledger_fills WHERE market=? AND alias_of IS NULL AND json_extract(value,'$.plan_id')=? LIMIT 1")?.is_some() {
        return Ok(RuleResult::Invalid(409,"计划已关联成交，请先解除关联"));
    }
    if tx.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name='review_ledger_refs'", [], |_| Ok(())).optional()?.is_some() &&
       exists("SELECT 1 FROM review_ledger_refs WHERE market=? AND kind='plan' AND record_id=? LIMIT 1")?.is_some() {
        return Ok(RuleResult::Invalid(409,"计划已被复盘引用，请先移除引用"));
    }
    for table in [
        "ledger_plan_bars",
        "ledger_plan_daily",
        "ledger_plan_daily_status",
        "ledger_plans",
    ] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE market=? AND id=?"),
            [market, id],
        )?;
    }
    tx.execute("DELETE FROM ledger_requests WHERE market=? AND kind IN ('plan','plan-edit') AND record_id=?", [market,id])?;
    tx.commit()?;
    Ok(RuleResult::Saved(json!({"deleted":true,"id":id})))
}

pub struct Change<'a> {
    pub market: &'a str,
    pub id: Option<&'a str>,
    pub revision: i64,
    pub request: Option<&'a str>,
    pub fingerprint: &'a str,
    pub fields: &'a str,
}

pub fn save<E>(
    path: &Path,
    change: Change<'_>,
    new_id: impl FnOnce() -> std::result::Result<String, E>,
    now: impl FnOnce() -> std::result::Result<String, E>,
    encode: impl FnOnce(&Value) -> std::result::Result<String, E>,
) -> Result<std::result::Result<RuleResult, E>> {
    let Change {
        market,
        id,
        revision,
        request,
        fingerprint,
        fields,
    } = change;
    let Ok(mut fields) = serde_json::from_str::<Value>(fields) else {
        return Ok(Ok(RuleResult::Legacy));
    };
    let mut db = crate::open_wal(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let kind = if id.is_some() { "plan-edit" } else { "plan" };
    if let Some(key) = request {
        let receipt = tx.query_row("SELECT fingerprint,record_id FROM ledger_requests WHERE market=? AND kind=? AND request_id=?",
            [market,kind,key], |r| Ok(r.get_ref(0)?.as_str().ok().zip(r.get_ref(1)?.as_str().ok())
                .map(|(fp, id)| (fp.to_owned(), id.to_owned())))).optional()?;
        if let Some(receipt) = receipt {
            let Some((prior, record)) = receipt else {
                return Ok(Ok(RuleResult::Legacy));
            };
            if prior != fingerprint {
                return Ok(Ok(RuleResult::Invalid(409, "相同请求编号已用于不同内容")));
            }
            return Ok(Ok(read_plan(&tx, market, id.unwrap_or(&record))?));
        }
    }
    let remember = |id: &str| -> Result<()> {
        if let Some(key) = request {
            tx.execute(
                "INSERT INTO ledger_requests VALUES(?,?,?,?,?)",
                [market, kind, key, fingerprint, id],
            )?;
        }
        Ok(())
    };
    let created;
    let ident;
    let (revision, effective) = if let Some(id) = id {
        ident = id.to_owned();
        let previous = read_plan(&tx, market, id)?;
        let RuleResult::Saved(prior) = previous else {
            return Ok(Ok(previous));
        };
        let (Some(version), Some(start), Some(symbol), Some(side)) = (
            prior["revision"].as_i64(),
            prior["created_at"].as_str(),
            prior["symbol"].as_str(),
            prior["side"].as_str(),
        ) else {
            return Ok(Ok(RuleResult::Legacy));
        };
        if version != revision {
            return Ok(Ok(RuleResult::Invalid(
                409,
                "交易计划已更新，请读取最新版本",
            )));
        }
        if fields["symbol"] != symbol || fields["side"] != side {
            return Ok(Ok(RuleResult::Invalid(
                422,
                "修改计划不能变更标的或交易方向",
            )));
        }
        remember(id)?;
        if fields.get("details").is_none() {
            if let Some(details) = prior.get("details") {
                let mut details = details.clone();
                if !details.is_null() && fields["trigger"] != prior["trigger"] {
                    let Some(object) = details.as_object_mut() else {
                        return Ok(Ok(RuleResult::Legacy));
                    };
                    if !object.is_empty() {
                        object.insert("entry_note".into(), fields["trigger"].clone());
                    }
                }
                fields["details"] = details;
            }
        }
        created = start.to_owned();
        (
            revision + 1,
            match now() {
                Ok(stamp) => stamp,
                Err(e) => return Ok(Err(e)),
            },
        )
    } else {
        ident = match new_id() {
            Ok(id) => id,
            Err(e) => return Ok(Err(e)),
        };
        created = match now() {
            Ok(stamp) => stamp,
            Err(e) => return Ok(Err(e)),
        };
        remember(&ident)?;
        (1, created.clone())
    };
    fields["id"] = Value::from(ident.as_str());
    fields["market"] = Value::from(market);
    fields["revision"] = Value::from(revision);
    fields["created_at"] = Value::from(created);
    fields["updated_at"] = Value::from(effective.as_str());
    let text = match encode(&fields) {
        Ok(text) => text,
        Err(e) => return Ok(Err(e)),
    };
    tx.execute(
        "INSERT INTO ledger_plans VALUES(?,?,?,?,?,?)",
        params![
            market,
            ident,
            fields["symbol"].as_str(),
            revision,
            effective,
            text
        ],
    )?;
    let result = read_plan(&tx, market, &ident)?;
    if matches!(result, RuleResult::Saved(_)) {
        tx.commit()?;
    }
    Ok(Ok(result))
}
