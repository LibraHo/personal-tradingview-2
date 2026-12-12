//! Optimistically version journal entries and refresh their ledger backlinks atomically.
use crate::review::{rule_rows, symbol, RuleResult};
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub const CLEAR_REFERENCES: &str =
    "DELETE FROM review_ledger_refs WHERE market=? AND journal_kind=? AND day=?";
pub const ADD_REFERENCE: &str = "INSERT INTO review_ledger_refs VALUES(?,?,?,?,?)";

pub const DAY_TEXT: [&str; 4] = ["context", "reason", "lesson", "plan"];
pub const WEEK_TEXT: [&str; 2] = ["action", "summary"];
pub const BAD_RULE: &str = "勾选的纪律已停用或不属于当前市场，请核对";
pub const BAD_SYMBOL: &str = "标的代码不属于当前市场或格式不正确";
pub const DUPLICATE: &str = "关联标的不能重复";
pub const BAD_FOCUS: &str = "重点纪律不属于当前市场";
pub const FOCUS_TITLE: &str = "SELECT title FROM review_rules WHERE market=? AND id=?";
pub const REVISION: &str = "这条记录已在其他页面更新。当前草稿已保留，请重新读取后核对。";

pub fn references(texts: impl Iterator<Item = String>) -> Vec<(String, String, String)> {
    let mut items: Vec<(String, String, String)> = Vec::new();
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    for field in texts {
        let mut rest = field.as_str();
        while let Some(open) = rest.find("[[") {
            let text = &rest[open + 2..];
            let end = text
                .char_indices()
                .take(202)
                .find(|(_, c)| matches!(c, '[' | ']' | '\r' | '\n'));
            if let Some((end, ']')) = end {
                if text[end..].starts_with("]]") {
                    let token = &text[..end];
                    let (key, label) = token
                        .split_once('|')
                        .map_or((token, None), |(k, l)| (k, Some(l)));
                    if let Some((kind, id)) = key.split_once(':') {
                        if matches!(kind, "plan" | "fill")
                            && id.len() == 32
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                            && label.is_none_or(|s| {
                                !s.is_empty() && !s.contains('|') && s.chars().count() <= 160
                            })
                        {
                            let key = (kind.to_owned(), id.to_owned());
                            let i = *seen.entry(key).or_insert_with(|| {
                                items.push((kind.to_owned(), id.to_owned(), String::new()));
                                items.len() - 1
                            });
                            items[i].2 = label.unwrap_or("").to_owned();
                            rest = &text[end + 2..];
                            continue;
                        }
                    }
                }
            }
            rest = &rest[open + 1..];
        }
    }
    items
}

pub fn journal(weekly: bool) -> (&'static str, &'static str) {
    if weekly {
        ("review_weeks", "week")
    } else {
        ("review_days", "day")
    }
}

fn day(db: &Connection, market: &str, mut body: Value, old: &Value) -> Result<RuleResult> {
    let Some(catalog) = rule_rows(db, market)? else {
        return Ok(RuleResult::Legacy);
    };
    let catalog: HashMap<_, _> = catalog
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?, row)))
        .collect();
    let mut snapshots = HashMap::new();
    if !old.is_null() {
        let Some(items) = old["violations"].as_array() else {
            return Ok(RuleResult::Legacy);
        };
        for item in items {
            let Some(id) = item["id"].as_str() else {
                return Ok(RuleResult::Legacy);
            };
            snapshots.insert(id, item);
        }
    }
    let Some(ids) = body["violations"].as_array() else {
        return Ok(RuleResult::Legacy);
    };
    let mut checked = HashSet::new();
    let mut violations = Vec::new();
    for rid in ids {
        let Some(id) = rid.as_str() else {
            return Ok(RuleResult::Legacy);
        };
        if !checked.insert(id) {
            continue;
        }
        let Some(rule) = catalog
            .get(id)
            .filter(|r| r["active"] == true || snapshots.contains_key(id))
        else {
            return Ok(RuleResult::Invalid(422, BAD_RULE));
        };
        violations.push(
            snapshots
                .get(id)
                .map(|v| (*v).clone())
                .unwrap_or_else(|| json!({"id":id,"title":rule["title"]})),
        );
    }
    body["violations"] = Value::Array(violations);
    let Some(symbols) = body["symbols"].as_array_mut() else {
        return Ok(RuleResult::Legacy);
    };
    let mut seen = HashSet::new();
    let trim = |c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c);
    for item in symbols {
        let (Some(code), Some(name)) = (item["symbol"].as_str(), item["name"].as_str()) else {
            return Ok(RuleResult::Legacy);
        };
        let raw = code.trim_matches(trim);
        if !raw.is_ascii() {
            return Ok(RuleResult::Legacy);
        }
        let code = raw.to_ascii_uppercase();
        if !symbol(&code, market) {
            return Ok(RuleResult::Invalid(422, BAD_SYMBOL));
        }
        if !seen.insert(code.clone()) {
            return Ok(RuleResult::Invalid(422, DUPLICATE));
        }
        let name = name.trim_matches(trim).to_owned();
        item["symbol"] = Value::String(code);
        item["name"] = Value::String(name);
    }
    Ok(RuleResult::Saved(body))
}

fn week(db: &Connection, market: &str, mut body: Value, old: &Value) -> Result<RuleResult> {
    let Some(focus) = body["focus_rule_id"].as_str() else {
        return Ok(RuleResult::Legacy);
    };
    body["focus_title"] = if focus.is_empty() {
        Value::String(String::new())
    } else {
        let title: Option<String> = db
            .query_row(FOCUS_TITLE, params![market, focus], |r| r.get(0))
            .optional()?;
        let Some(title) = title else {
            return Ok(RuleResult::Invalid(422, BAD_FOCUS));
        };
        if old.get("focus_rule_id").is_some_and(|id| id == focus) {
            let Some(saved) = old.get("focus_title") else {
                return Ok(RuleResult::Legacy);
            };
            saved.clone()
        } else {
            Value::String(title)
        }
    };
    Ok(RuleResult::Saved(body))
}

pub struct Entry<'a> {
    pub path: &'a Path,
    pub market: &'a str,
    pub day: &'a str,
    pub weekly: bool,
    pub revision: i64,
    pub body: &'a str,
}

// A partial HTTP request reuses the same model validation as a full request
// while this transaction still owns its revision. No callback performs I/O.
pub fn write_entry<E>(
    entry: Entry<'_>,
    merge: impl FnOnce(&str) -> std::result::Result<String, E>,
    clock: impl FnOnce() -> std::result::Result<f64, E>,
) -> Result<std::result::Result<RuleResult, E>> {
    let Entry {
        path,
        market,
        day: date,
        weekly,
        revision,
        body,
    } = entry;
    let (table, key) = journal(weekly);
    let mut db = crate::open_existing_writer(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let sql = format!("SELECT value FROM {table} WHERE market=? AND {key}=?");
    let stored = tx
        .query_row(&sql, params![market, date], |r| {
            Ok(crate::review::read_json(r.get_ref(0)?))
        })
        .optional()?;
    let old = match stored {
        None => Value::Null,
        Some(Some(value)) => value,
        Some(None) => return Ok(Ok(RuleResult::Legacy)),
    };
    let old_version = if old.is_null() {
        0
    } else if let Some(v) = old["revision"].as_i64() {
        v
    } else {
        return Ok(Ok(RuleResult::Legacy));
    };
    if old_version != revision {
        return Ok(Ok(RuleResult::Invalid(409, REVISION)));
    }
    let raw = if body.is_empty() {
        match merge(&old.to_string()) {
            Ok(value) => value,
            Err(e) => return Ok(Err(e)),
        }
    } else {
        body.to_owned()
    };
    let Ok(payload) = serde_json::from_str(&raw) else {
        return Ok(Ok(RuleResult::Legacy));
    };
    let outcome = if weekly {
        week(&tx, market, payload, &old)?
    } else {
        day(&tx, market, payload, &old)?
    };
    let RuleResult::Saved(mut record) = outcome else {
        return Ok(Ok(outcome));
    };
    let fields: &[&str] = if weekly { &WEEK_TEXT } else { &DAY_TEXT };
    let Some(texts) = fields
        .iter()
        .map(|k| record[*k].as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(Ok(RuleResult::Legacy));
    };
    let updated = match clock() {
        Ok(value) => value,
        Err(e) => return Ok(Err(e)),
    };
    let mut links = Vec::new();
    tx.execute(CLEAR_REFERENCES, params![market, key, date])?;
    for (kind, id, label) in references(texts.into_iter()) {
        let sql = if kind == "plan" {
            "SELECT EXISTS(SELECT 1 FROM ledger_plans WHERE market=? AND id=?)"
        } else {
            "SELECT EXISTS(SELECT 1 FROM ledger_fills WHERE market=? AND id=?)"
        };
        if !tx.query_row(sql, params![market, id], |r| r.get::<_, bool>(0))? {
            return Ok(Ok(RuleResult::Invalid(
                422,
                "引用的计划或成交不在当前市场，请重新选择",
            )));
        }
        tx.execute(ADD_REFERENCE, params![market, key, date, kind, id])?;
        links.push(json!({"kind":kind,"id":id,"label":label}));
    }
    record["market"] = Value::from(market);
    record[key] = Value::from(date);
    record["revision"] = Value::from(revision + 1);
    record["updated"] = Value::from(updated);
    record["references"] = Value::Array(links);
    let upsert=format!("INSERT INTO {table} VALUES(?,?,?) ON CONFLICT(market,{key}) DO UPDATE SET value=excluded.value");
    tx.execute(&upsert, params![market, date, record.to_string()])?;
    tx.commit()?;
    Ok(Ok(RuleResult::Saved(record)))
}
