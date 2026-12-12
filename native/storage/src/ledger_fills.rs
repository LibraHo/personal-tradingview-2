//! Manual executions and plan links share the transaction used to construct their
//! returned candidate/alias list. A retry returns the current canonical execution.
use crate::ledger::{fill_view, plan, same_field};
use crate::review::{read_json, RuleResult};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};

const NO_PLAN: &str = "计划不存在";
const NO_FILL: &str = "成交不存在";

pub(super) enum Failure<E> {
    Sql(rusqlite::Error),
    Codec(E),
    Rule(u16, &'static str),
    Legacy,
}
impl<E> From<rusqlite::Error> for Failure<E> {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}
pub(super) type Outcome<T, E> = std::result::Result<T, Failure<E>>;

pub enum Change<'a> {
    Review {
        fill: &'a str,
        body: &'a str,
    },
    Reconcile {
        manual: &'a str,
        broker: &'a str,
    },
    Manual {
        fields: &'a str,
        account: &'a str,
        broker: Option<&'a str>,
        plan: Option<&'a str>,
        source: &'a str,
        request: &'a str,
        fingerprint: &'a str,
    },
    Link {
        plan: &'a str,
        fill: &'a str,
        revision: i64,
        unlink: bool,
    },
}

fn fill_record<E>(db: &Connection, market: &str, id: &str) -> Outcome<Value, E> {
    let found=db.query_row("SELECT canonical.value FROM ledger_fills record LEFT JOIN ledger_fills canonical ON canonical.id=COALESCE(record.alias_of,record.id) WHERE record.market=? AND record.id=?",
        params![market,id],|row|Ok(read_json(row.get_ref(0)?))).optional()?;
    found
        .ok_or(Failure::Rule(404, NO_FILL))?
        .ok_or(Failure::Legacy)
}

fn plan_record<E>(db: &Connection, market: &str, id: &str) -> Outcome<Value, E> {
    let record = plan(db, market, id)?.ok_or(Failure::Legacy)?;
    if record.is_null() {
        return Err(Failure::Rule(404, NO_PLAN));
    }
    Ok(record)
}

pub const WRITE_FILL: &str = "INSERT INTO ledger_fills(id,market,account,symbol,code,at,broker_id,value) VALUES(?,?,?,?,?,?,?,?)
        ON CONFLICT(id) DO UPDATE SET account=excluded.account,symbol=excluded.symbol,code=excluded.code,
        at=excluded.at,broker_id=excluded.broker_id,value=excluded.value";

pub fn check_link(
    plan_symbol: &str,
    fill_symbol: &str,
    plan_side: &str,
    side: &str,
) -> Result<(), &'static str> {
    if plan_symbol != fill_symbol {
        return Err("计划与成交的标的不一致");
    }
    if plan_side
        != if side.starts_with("SELL") {
            "SELL"
        } else {
            "BUY"
        }
    {
        return Err("计划与成交的方向不符");
    }
    Ok(())
}

pub fn include_revision(active: Option<bool>, review: bool) -> Result<bool, &'static str> {
    match active {
        Some(true) => Ok(true),
        _ if review => Ok(false),
        None => Err("这笔成交发生时计划尚未建立，请按计划外交易复盘"),
        Some(false) => Err("成交时该计划未生效或方向不符"),
    }
}

fn snapshot<E>(plan: &Value, fill: &Value, review: bool) -> Outcome<Value, E> {
    let field = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(Failure::Legacy)
    };
    check_link(
        &field(plan.get("symbol"))?,
        &field(fill.get("symbol"))?,
        &field(plan.get("side"))?,
        &field(fill.get("side"))?,
    )
    .map_err(|message| Failure::Rule(422, message))?;
    let at = fill["at"].as_str().ok_or(Failure::Legacy)?;
    let mut eligible = None;
    for version in plan["history"].as_array().ok_or(Failure::Legacy)? {
        if version["updated_at"].as_str().ok_or(Failure::Legacy)? <= at {
            eligible = Some(version)
        }
    }
    let active = match eligible {
        Some(v) => Some(v.get("status").ok_or(Failure::Legacy)? == "active"),
        None => None,
    };
    if include_revision(active, review).map_err(|message| Failure::Rule(422, message))? {
        Ok(eligible.cloned().ok_or(Failure::Legacy)?)
    } else {
        Ok(Value::Null)
    }
}

pub(super) fn write<E>(
    db: &Connection,
    fill: &Value,
    encode: &impl Fn(&Value) -> std::result::Result<String, E>,
) -> Outcome<(), E> {
    let mut columns = Vec::with_capacity(6);
    for key in ["id", "market", "account", "symbol", "code", "at"] {
        columns.push(fill[key].as_str().ok_or(Failure::Legacy)?);
    }
    let broker = match fill.get("broker_id") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_str().ok_or(Failure::Legacy)?),
    };
    let raw = encode(fill).map_err(Failure::Codec)?;
    db.execute(
        WRITE_FILL,
        params![
            columns[0], columns[1], columns[2], columns[3], columns[4], columns[5], broker, raw
        ],
    )?;
    Ok(())
}

fn apply<E>(
    db: &Connection,
    market: &str,
    change: Change<'_>,
    new_id: impl FnOnce() -> std::result::Result<String, E>,
    encode: &impl Fn(&Value) -> std::result::Result<String, E>,
) -> Outcome<Value, E> {
    match change {
        Change::Review { fill, body } => review_group(db, market, fill, body, encode),
        Change::Reconcile { manual, broker } => reconcile(db, market, manual, broker, encode),
        Change::Manual {
            fields,
            account,
            broker,
            plan,
            source,
            request,
            fingerprint,
        } => {
            let fields: Value = serde_json::from_str(fields).map_err(|_| Failure::Legacy)?;
            if !fields.is_object() {
                return Err(Failure::Legacy);
            }
            let receipt=db.query_row("SELECT fingerprint,record_id FROM ledger_requests WHERE market=? AND kind='fill' AND request_id=?",
                [market,request],|r|Ok(r.get_ref(0)?.as_str().ok().zip(r.get_ref(1)?.as_str().ok()).map(|(fp,id)|(fp.to_owned(),id.to_owned())))).optional()?;
            if let Some(prior) = receipt {
                let (previous, id) = prior.ok_or(Failure::Legacy)?;
                if previous != fingerprint {
                    return Err(Failure::Rule(409, "相同请求编号已用于不同内容"));
                }
                return fill_record(db, market, &id);
            }
            let existing = db
                .query_row(
                    "SELECT value FROM ledger_fills WHERE market=? AND account=? AND broker_id=?",
                    params![market, account, broker],
                    |r| Ok(read_json(r.get_ref(0)?)),
                )
                .optional()?;
            let plan = plan.filter(|p| !p.is_empty());
            let result = if let Some(existing) = existing {
                let prior = existing.ok_or(Failure::Legacy)?;
                for (k, value) in fields.as_object().ok_or(Failure::Legacy)? {
                    if !same_field(prior.get(k).ok_or(Failure::Legacy)?, value)
                        .ok_or(Failure::Legacy)?
                    {
                        return Err(Failure::Rule(
                            409,
                            "此账户的成交编号已存在，但明细不同，请核对",
                        ));
                    }
                }
                if plan.is_some() && prior.get("plan_id").ok_or(Failure::Legacy)?.as_str() != plan {
                    return Err(Failure::Rule(
                        409,
                        "此账户的成交编号已存在，但明细不同，请核对",
                    ));
                }
                prior
            } else {
                if market == "US"
                    && broker.is_some()
                    && db
                        .query_row(
                            "SELECT 1 FROM ledger_cancelled WHERE account=? AND broker_id=?",
                            params![account, broker],
                            |_| Ok(()),
                        )
                        .optional()?
                        .is_some()
                {
                    return Err(Failure::Rule(409, "此券商成交编号已撤销，请先核对记录"));
                }
                let mut fill = fields;
                fill["id"] = new_id().map_err(Failure::Codec)?.into();
                fill["market"] = market.into();
                fill["account"] = account.into();
                fill["broker_id"] = broker.into();
                fill["source"] = source.into();
                fill["broker_status"] = "OK".into();
                fill["revision"] = 1.into();
                fill["plan_id"] = plan.into();
                fill["review"] = Value::Null;
                fill["plan_snapshot"] = match plan {
                    Some(id) => snapshot(&plan_record(db, market, id)?, &fill, false)?,
                    None => Value::Null,
                };
                write(db, &fill, encode)?;
                fill
            };
            db.execute(
                "INSERT INTO ledger_requests VALUES(?,'fill',?,?,?)",
                params![
                    market,
                    request,
                    fingerprint,
                    result["id"].as_str().ok_or(Failure::Legacy)?
                ],
            )?;
            Ok(result)
        }
        Change::Link {
            plan,
            fill: id,
            revision,
            unlink,
        } => {
            let record = plan_record(db, market, plan)?;
            let mut fill = fill_record(db, market, id)?;
            if fill["revision"].as_i64().ok_or(Failure::Legacy)? != revision {
                return Err(Failure::Rule(409, "成交已更新，请读取最新版本"));
            }
            if unlink {
                if fill["plan_id"] != plan {
                    return Err(Failure::Rule(409, "该成交没有关联此计划"));
                }
                fill["plan_id"] = Value::Null;
                fill["plan_snapshot"] = Value::Null;
            } else {
                if fill["broker_status"] == "CANCELLED" {
                    return Err(Failure::Rule(422, "成交已撤销"));
                }
                if !fill["plan_id"].is_null() && fill["plan_id"] != plan {
                    return Err(Failure::Rule(409, "成交已关联其他计划，请先解除关联"));
                }
                fill["plan_snapshot"] = snapshot(&record, &fill, true)?;
                fill["plan_id"] = plan.into();
            }
            fill["revision"] = revision.checked_add(1).ok_or(Failure::Legacy)?.into();
            write(db, &fill, encode)?;
            Ok(fill)
        }
    }
}

pub fn change<E>(
    path: &Path,
    market: &str,
    op: Change<'_>,
    new_id: impl FnOnce() -> std::result::Result<String, E>,
    encode: impl Fn(&Value) -> std::result::Result<String, E>,
) -> rusqlite::Result<std::result::Result<RuleResult, E>> {
    let mut db = crate::open_existing_writer(path)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    Ok(Ok(match apply(&tx, market, op, new_id, &encode) {
        Ok(fill) => match fill_view(&tx, fill)? {
            Some(record) => {
                tx.commit()?;
                RuleResult::Saved(record)
            }
            None => RuleResult::Legacy,
        },
        Err(Failure::Rule(code, msg)) => RuleResult::Invalid(code, msg),
        Err(Failure::Legacy) => RuleResult::Legacy,
        Err(Failure::Sql(e)) => return Err(e),
        Err(Failure::Codec(e)) => return Ok(Err(e)),
    }))
}

pub(super) fn increment<E>(record: &mut Value) -> Outcome<(), E> {
    record["revision"] = record["revision"]
        .as_i64()
        .and_then(|v| v.checked_add(1))
        .ok_or(Failure::Legacy)?
        .into();
    Ok(())
}

fn group_ids<E>(review: &Value) -> Outcome<Vec<String>, E> {
    match review {
        Value::Null => Ok(Vec::new()),
        Value::Object(map) if map.get("group_ids").is_none() => Ok(Vec::new()),
        Value::Object(map) => map["group_ids"]
            .as_array()
            .ok_or(Failure::Legacy)?
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or(Failure::Legacy))
            .collect(),
        _ => Err(Failure::Legacy),
    }
}
fn canonical_group<E>(
    db: &Connection,
    market: &str,
    review: &Value,
) -> Outcome<BTreeSet<String>, E> {
    let mut result = BTreeSet::new();
    for id in group_ids(review)? {
        let canonical = db
            .query_row(
                "SELECT COALESCE(alias_of,id) FROM ledger_fills WHERE market=? AND id=?",
                [market, &id],
                |r| Ok(r.get_ref(0)?.as_str().ok().map(str::to_owned)),
            )
            .optional()?;
        result.insert(canonical.flatten().ok_or(Failure::Legacy)?);
    }
    Ok(result)
}
pub(super) fn load_snapshot<E>(
    db: &Connection,
    market: &str,
    id: &Value,
    fill: &Value,
) -> Outcome<Value, E> {
    match id {
        Value::Null => Ok(Value::Null),
        Value::String(s) if s.is_empty() => Ok(Value::Null),
        Value::String(s) => snapshot(&plan_record(db, market, s)?, fill, true),
        _ => Err(Failure::Legacy),
    }
}
fn has_review<E>(fill: &Value) -> Outcome<bool, E> {
    match fill.get("review") {
        Some(Value::Object(r)) => Ok(!r.is_empty()),
        Some(Value::Null) => Ok(false),
        _ => Err(Failure::Legacy),
    }
}

fn review_group<E>(
    db: &Connection,
    market: &str,
    id: &str,
    raw: &str,
    encode: &impl Fn(&Value) -> std::result::Result<String, E>,
) -> Outcome<Value, E> {
    let body: Value = serde_json::from_str(raw).map_err(|_| Failure::Legacy)?;
    let mut primary = fill_record(db, market, id)?;
    if body["revision"].as_i64().ok_or(Failure::Legacy)?
        != primary["revision"].as_i64().ok_or(Failure::Legacy)?
    {
        return Err(Failure::Rule(409, "成交或复盘已更新，请读取最新版本"));
    }
    if let Some(plan) = body.get("plan_id") {
        primary["plan_snapshot"] = load_snapshot(db, market, plan, &primary)?;
        primary["plan_id"] = plan.as_str().filter(|s| !s.is_empty()).into();
    }
    let primary_id = primary["id"].as_str().ok_or(Failure::Legacy)?.to_owned();
    let requested = if body.get("group_ids").is_some() {
        group_ids(&body)?
    } else {
        group_ids(&primary["review"])?
    };
    let mut peers = Vec::new();
    let mut seen = HashSet::from([primary_id.clone()]);
    for id in requested {
        let item = fill_record(db, market, &id)?;
        let canonical = item["id"].as_str().ok_or(Failure::Legacy)?.to_owned();
        if seen.insert(canonical.clone()) {
            peers.push((canonical, item))
        }
    }
    let mut old = canonical_group(db, market, &primary["review"])?;
    old.remove(&primary_id);
    for (id, peer) in &peers {
        if peer.get("account").ok_or(Failure::Legacy)?
            != primary.get("account").ok_or(Failure::Legacy)?
            || peer.get("symbol").ok_or(Failure::Legacy)?
                != primary.get("symbol").ok_or(Failure::Legacy)?
        {
            return Err(Failure::Rule(422, "合并复盘只支持同账户、同标的的成交"));
        }
        let expected = body["group_revisions"].get(id);
        if let Some(revision) = expected {
            if revision.as_i64().ok_or(Failure::Legacy)?
                != peer["revision"].as_i64().ok_or(Failure::Legacy)?
            {
                return Err(Failure::Rule(409, "选中的成交已更新，请刷新后核对"));
            }
        }
        if has_review(peer)? && !old.contains(id) {
            if !group_ids(&peer["review"])?.is_empty() || expected.is_none() {
                return Err(Failure::Rule(
                    409,
                    "选中的成交已有复盘，请先核对其版本及分组",
                ));
            }
        }
    }
    for id in old.into_iter().filter(|id| !seen.contains(id)) {
        let mut peer = fill_record(db, market, &id)?;
        if let Some(rev) = body["group_revisions"].get(&id) {
            if rev.as_i64().ok_or(Failure::Legacy)?
                != peer["revision"].as_i64().ok_or(Failure::Legacy)?
            {
                return Err(Failure::Rule(409, "移出分组的成交已更新，请刷新后核对"));
            }
        }
        if has_review(&peer)? {
            peer["review"]["group_ids"] = Value::Array(vec![]);
            increment(&mut peer)?;
            write(db, &peer, encode)?;
        }
    }
    let mut ids = vec![primary_id.clone()];
    ids.extend(peers.iter().map(|(id, _)| id.clone()));
    let mut note = serde_json::Map::new();
    for k in ["execution", "quality", "note"] {
        note.insert(k.into(), body[k].clone());
    }
    for (id, fill) in std::iter::once((&primary_id, &mut primary))
        .chain(peers.iter_mut().map(|(id, p)| (&*id, p)))
    {
        note.insert(
            "group_ids".into(),
            Value::from(
                ids.iter()
                    .filter(|other| *other != id)
                    .cloned()
                    .collect::<Vec<_>>(),
            ),
        );
        fill["review"] = Value::Object(note.clone());
        increment(fill)?;
        write(db, fill, encode)?;
    }
    Ok(primary)
}

fn reconcile<E>(
    db: &Connection,
    market: &str,
    manual_id: &str,
    broker_id: &str,
    encode: &impl Fn(&Value) -> std::result::Result<String, E>,
) -> Outcome<Value, E> {
    if market != "US" {
        return Err(Failure::Rule(422, "此操作仅用于核对美股券商成交"));
    }
    let manual = fill_record(db, market, manual_id)?;
    let broker = fill_record(db, market, broker_id)?;
    let m = manual["id"].as_str().ok_or(Failure::Legacy)?;
    let b = broker["id"].as_str().ok_or(Failure::Legacy)?;
    if m == b {
        if manual_id == broker_id {
            return Err(Failure::Rule(422, "请分别选择手工记录与券商记录"));
        }
        return Ok(manual);
    }
    if !crate::ledger::candidate(&manual, &broker).ok_or(Failure::Legacy)? {
        return Err(Failure::Rule(
            409,
            "成交记录未匹配，请核对账户、合约、方向、数量、价格及时间",
        ));
    }
    let group = |r: &Value| -> Outcome<BTreeSet<String>, E> {
        let mut g = canonical_group(db, market, &r["review"])?;
        g.remove(m);
        g.remove(b);
        Ok(g)
    };
    let mut peers = group(&manual)?;
    let others = group(&broker)?;
    if has_review(&manual)? && has_review(&broker)? {
        for k in ["execution", "quality", "note"] {
            if manual["review"].get(k).ok_or(Failure::Legacy)?
                != broker["review"].get(k).ok_or(Failure::Legacy)?
            {
                return Err(Failure::Rule(
                    409,
                    "两条记录已有不同复盘，请核对并处理后合并",
                ));
            }
        }
        if !peers.is_empty() && !others.is_empty() && peers != others {
            return Err(Failure::Rule(409, "两条记录位于不同的复盘组，请先核对分组"));
        }
    }
    let manual_plan = manual.get("plan_id").ok_or(Failure::Legacy)?;
    let broker_plan = broker.get("plan_id").ok_or(Failure::Legacy)?;
    let has_plan = |id: &Value| -> Outcome<bool, E> {
        match id {
            Value::Null => Ok(false),
            Value::String(s) => Ok(!s.is_empty()),
            _ => Err(Failure::Legacy),
        }
    };
    let use_manual = has_plan(manual_plan)?;
    if use_manual && has_plan(broker_plan)? && manual_plan != broker_plan {
        return Err(Failure::Rule(409, "两条记录关联的计划不同，请核对"));
    }
    let mut merged = broker.clone();
    merged["id"] = m.into();
    merged["plan_id"] = if use_manual { manual_plan } else { broker_plan }.clone();
    merged["plan_snapshot"] = load_snapshot(db, market, &merged["plan_id"], &broker)?;
    if has_review(&manual)? {
        merged["review"] = manual["review"].clone();
    }
    merged["revision"] = manual["revision"]
        .as_i64()
        .ok_or(Failure::Legacy)?
        .max(broker["revision"].as_i64().ok_or(Failure::Legacy)?)
        .into();
    increment(&mut merged)?;
    db.execute(
        "UPDATE ledger_fills SET alias_of=?,broker_id=NULL WHERE id=?",
        [m, b],
    )?;
    if has_review(&merged)? {
        peers.extend(others);
        merged["review"]["group_ids"] = Value::from(peers.iter().cloned().collect::<Vec<_>>());
        let mut all = peers.clone();
        all.insert(m.into());
        for id in peers {
            let mut peer = fill_record(db, market, &id)?;
            if !peer["review"].is_object() {
                return Err(Failure::Legacy);
            }
            peer["review"]["group_ids"] = Value::from(
                all.iter()
                    .filter(|other| **other != id)
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            increment(&mut peer)?;
            write(db, &peer, encode)?;
        }
    }
    write(db, &merged, encode)?;
    Ok(merged)
}
