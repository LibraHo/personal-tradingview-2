//! Plan revisions, visible fills, position snapshots and review exports share
//! the same SQLite read transaction. Broker sync never writes through this API.
use crate::review::{annotate, read_json, rule_rows, sqlite_value};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use rusqlite::{
    params, params_from_iter, types::Value as Cell, Connection, OptionalExtension, Result,
};
use serde_json::{json, Value};

pub const PLAN_VERSIONS: &str =
    "SELECT value FROM ledger_plans WHERE market=? AND id=? ORDER BY revision";
pub const CANDIDATES: &str = "SELECT value FROM ledger_fills WHERE market=? AND account=? AND code=? AND at BETWEEN ? AND ? AND id<>? AND alias_of IS NULL";
pub const ALIASES: &str = "SELECT id FROM ledger_fills WHERE market=?1 AND alias_of=(SELECT COALESCE(alias_of,id) FROM ledger_fills WHERE market=?1 AND id=?2) ORDER BY id";
pub const CANDIDATE_FIELDS: [&str; 10] = [
    "market", "account", "code", "symbol", "side", "qty", "price", "expiry", "strike", "right",
];

pub fn broker_source(source: &str) -> bool {
    source == "opend" || source.starts_with("broker:")
}

pub fn reference_queries(is_fill: bool) -> (&'static str, &'static str, &'static str) {
    if is_fill {
        ("fill","SELECT COALESCE(alias_of,id) FROM ledger_fills WHERE market=? AND id=?",
                 "SELECT DISTINCT journal_kind,day FROM review_ledger_refs WHERE market=?1 AND kind=?2 AND (record_id=?3 OR record_id IN (SELECT id FROM ledger_fills WHERE market=?1 AND alias_of=?3)) ORDER BY day DESC,journal_kind")
    } else {
        ("plan","SELECT id FROM ledger_plans WHERE market=? AND id=? LIMIT 1",
                 "SELECT DISTINCT journal_kind,day FROM review_ledger_refs WHERE market=?1 AND kind=?2 AND record_id=?3 ORDER BY day DESC,journal_kind")
    }
}

pub struct Page<'a> {
    pub market: &'a str,
    pub symbol: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub limit: Option<usize>,
    pub offset: i64,
}

fn values(db: &Connection, sql: &str, args: &[Cell]) -> Result<Option<Vec<Value>>> {
    let mut stmt = db.prepare_cached(sql)?;
    let mut rows = stmt.query(params_from_iter(args))?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let Some(value) = read_json(row.get_ref(0)?) else {
            return Ok(None);
        };
        result.push(value);
    }
    Ok(Some(result))
}

fn stamp(raw: &str) -> Option<DateTime<Utc>> {
    let t = DateTime::parse_from_rfc3339(raw).ok()?.with_timezone(&Utc);
    // Database writes use UTC microseconds. Keep exotic historic date formats
    // on the original parser, including Python's truncation of fractional digits.
    (raw == t.to_rfc3339_opts(SecondsFormat::Micros, false)).then_some(t)
}

pub(super) fn same_field(a: &Value, b: &Value) -> Option<bool> {
    if a.is_number() && b.is_number() {
        let (x, y) = (a.as_f64()?, b.as_f64()?);
        if x.abs() >= 9_007_199_254_740_992.0 || y.abs() >= 9_007_199_254_740_992.0 {
            return None;
        }
        Some(x == y)
    } else if a.is_boolean() || b.is_boolean() {
        None
    } else {
        Some(a == b)
    }
}

pub(super) fn candidate(manual: &Value, imported: &Value) -> Option<bool> {
    if broker_source(manual.get("source")?.as_str()?)
        || !broker_source(imported.get("source")?.as_str()?)
    {
        return Some(false);
    }
    match manual.get("broker_id") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s.is_empty() => {}
        Some(Value::String(_)) => return Some(false),
        _ => return None,
    }
    if imported.get("broker_status")? == "CANCELLED" {
        return Some(false);
    }
    for key in CANDIDATE_FIELDS {
        if !same_field(manual.get(key)?, imported.get(key)?)? {
            return Some(false);
        }
    }
    let delta = stamp(manual.get("at")?.as_str()?)? - stamp(imported.get("at")?.as_str()?)?;
    Some(delta.abs() < Duration::minutes(1))
}

pub(super) fn fill_view(db: &Connection, mut fill: Value) -> Result<Option<Value>> {
    let (Some(market), Some(account), Some(code), Some(id), Some(at)) = (
        fill["market"].as_str(),
        fill["account"].as_str(),
        fill["code"].as_str(),
        fill["id"].as_str(),
        fill["at"].as_str().and_then(stamp),
    ) else {
        return Ok(None);
    };
    let mut candidates = Vec::new();
    if market == "US" {
        let mut stmt = db.prepare_cached(CANDIDATES)?;
        let (Some(low), Some(high)) = (
            at.checked_sub_signed(Duration::minutes(1)),
            at.checked_add_signed(Duration::minutes(1)),
        ) else {
            return Ok(None);
        };
        let mut rows = stmt.query(params![
            market,
            account,
            code,
            low.to_rfc3339_opts(SecondsFormat::Micros, false),
            high.to_rfc3339_opts(SecondsFormat::Micros, false),
            id
        ])?;
        while let Some(row) = rows.next()? {
            let Some(other) = read_json(row.get_ref(0)?) else {
                return Ok(None);
            };
            let Some(matched) = candidate(&fill, &other).and_then(|yes| {
                if yes {
                    Some(true)
                } else {
                    candidate(&other, &fill)
                }
            }) else {
                return Ok(None);
            };
            if matched {
                let Some(id) = other.get("id") else {
                    return Ok(None);
                };
                candidates.push(id.clone());
            }
        }
    }
    let mut stmt = db.prepare_cached(ALIASES)?;
    let rows = stmt.query_map(params![market, id], |r| r.get::<_, String>(0))?;
    fill["aliases"] = Value::from(rows.collect::<Result<Vec<_>>>()?);
    fill["candidate_ids"] = Value::from(candidates);
    Ok(Some(fill))
}

pub const ACCOUNTS: &str =
    "SELECT account,as_of,complete,source FROM ledger_accounts WHERE market=? ORDER BY account";
pub struct BookQueries {
    pub plans: String,
    pub fills: String,
    pub positions: String,
}
pub fn book_queries(symbol: bool, kind: bool, paged: bool) -> BookQueries {
    let mut filter = if symbol {
        "market=? AND symbol=?"
    } else {
        "market=?"
    }
    .to_owned();
    let paging = if paged { " LIMIT ? OFFSET ?" } else { "" };
    let plans=format!("SELECT id,MAX(effective) last FROM ledger_plans WHERE {filter} GROUP BY id ORDER BY last DESC,id{paging}");
    if kind {
        filter.push_str(" AND json_extract(value,'$.kind')=?");
    }
    let fills=format!("SELECT value FROM ledger_fills WHERE {filter} AND alias_of IS NULL ORDER BY at DESC,id{paging}");
    let positions=format!("SELECT value FROM ledger_positions WHERE {filter} AND json_extract(value,'$.qty')<>0 ORDER BY account,code");
    BookQueries {
        plans,
        fills,
        positions,
    }
}

pub fn book(db: &Connection, page: Page<'_>) -> Result<Option<Value>> {
    let queries = book_queries(
        page.symbol.is_some_and(|s| !s.is_empty()),
        page.kind.is_some(),
        page.limit.is_some(),
    );
    let mut args = vec![Cell::from(page.market.to_owned())];
    if let Some(symbol) = page.symbol.filter(|s| !s.is_empty()) {
        args.push(symbol.to_owned().into());
    }
    let mut page_args = Vec::new();
    if let Some(limit) = page.limit {
        page_args.extend([Cell::Integer(limit as i64 + 1), Cell::Integer(page.offset)]);
    }
    let ids = {
        let mut stmt = db.prepare(&queries.plans)?;
        let rows = stmt.query_map(params_from_iter(args.iter().chain(&page_args)), |r| {
            r.get::<_, String>(0)
        })?;
        rows.collect::<Result<Vec<_>>>()?
    };
    let limit = page.limit.unwrap_or(usize::MAX);
    let mut plans = Vec::new();
    for id in ids.iter().take(limit) {
        let Some(latest) = plan(db, page.market, id)? else {
            return Ok(None);
        };
        if latest.is_null() {
            return Ok(None);
        }
        plans.push(latest);
    }
    if let Some(kind) = page.kind {
        args.push(kind.to_owned().into());
    }
    let mut fills = Vec::new();
    let mut more = ids.len() > limit;
    {
        let mut stmt = db.prepare(&queries.fills)?;
        let mut rows = stmt.query(params_from_iter(args.iter().chain(&page_args)))?;
        while let Some(row) = rows.next()? {
            if fills.len() == limit {
                more = true;
                break;
            }
            let Some(fill) = read_json(row.get_ref(0)?) else {
                return Ok(None);
            };
            let Some(projected) = fill_view(db, fill)? else {
                return Ok(None);
            };
            fills.push(projected);
        }
    }
    let sql = queries.positions;
    let Some(positions) = values(db, &sql, &args)? else {
        return Ok(None);
    };
    let mut stmt = db.prepare(ACCOUNTS)?;
    let mut accounts = Vec::new();
    let mut rows = stmt.query([page.market])?;
    while let Some(row) = rows.next()? {
        let mut account = serde_json::Map::new();
        for (i, key) in ["account", "as_of", "complete", "source"]
            .iter()
            .enumerate()
        {
            let Some(mut value) = sqlite_value(row.get_ref(i)?) else {
                return Ok(None);
            };
            if *key == "complete" {
                value = Value::Bool(match &value {
                    Value::Null => false,
                    Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
                    Value::String(s) => !s.is_empty(),
                    _ => return Ok(None),
                });
            }
            account.insert((*key).to_string(), value);
        }
        accounts.push(Value::Object(account));
    }
    let next = page
        .limit
        .filter(|_| more)
        .map(|v| Value::from(i128::from(page.offset) + v as i128));
    Ok(Some(
        json!({"plans":plans,"fills":fills,"positions":positions,"accounts":accounts,"next_offset":next}),
    ))
}

pub fn snapshot(
    path: &std::path::Path,
    page: Page<'_>,
    export: Option<f64>,
) -> Result<Option<Value>> {
    let mut db = crate::review::reader(path)?;
    let tx = db.transaction()?;
    let market = page.market;
    let Some(ledger) = book(&tx, page)? else {
        return Ok(None);
    };
    let Some(at) = export else {
        return Ok(Some(ledger));
    };
    let args = [market.to_owned().into()];
    let Some(rules) = rule_rows(&tx, market)? else {
        return Ok(None);
    };
    let Some(days) = values(&tx, crate::review::DAY_EXPORT, &args)? else {
        return Ok(None);
    };
    let Some(days) = days.into_iter().map(annotate).collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    let Some(weeks) = values(&tx, crate::review::WEEK_EXPORT, &args)? else {
        return Ok(None);
    };
    Ok(Some(
        json!({"version":2,"market":market,"exported_at":at,"rules":rules,"ledger":ledger,"days":days,"weeks":weeks}),
    ))
}

pub(super) fn plan(db: &Connection, market: &str, id: &str) -> Result<Option<Value>> {
    let Some(versions) = values(
        db,
        PLAN_VERSIONS,
        &[market.to_owned().into(), id.to_owned().into()],
    )?
    else {
        return Ok(None);
    };
    let Some(mut latest) = versions.last().cloned() else {
        return Ok(Some(Value::Null));
    };
    if !latest.is_object() {
        return Ok(None);
    }
    latest["history"] = Value::Array(versions);
    Ok(Some(latest))
}

pub const PLAN_FILL_IDS: &str = "SELECT id FROM ledger_fills WHERE market=? AND symbol=? AND alias_of IS NULL AND json_extract(value,'$.plan_id')=? ORDER BY at,id";
pub const PLAN_DAY_STATUS: &str =
    "SELECT expected_day,checked_at,error FROM ledger_plan_daily_status WHERE market=? AND id=?";
pub const PLAN_LATEST: [(&str, &str); 2] = [
    (
        "latest_bar",
        "SELECT value FROM ledger_plan_bars WHERE market=? AND id=? ORDER BY end DESC LIMIT 1",
    ),
    (
        "latest_daily",
        "SELECT value FROM ledger_plan_daily WHERE market=? AND id=? ORDER BY day DESC LIMIT 1",
    ),
];

pub fn history_query(daily: bool) -> (&'static str, &'static str) {
    if daily {
        ("SELECT value FROM ledger_plan_daily WHERE market=? AND id=? AND day<? ORDER BY day DESC LIMIT ?", "day")
    } else {
        ("SELECT value FROM ledger_plan_bars WHERE market=? AND id=? AND end<? ORDER BY end DESC LIMIT ?", "close_time")
    }
}

fn history_page(
    db: &Connection,
    market: &str,
    id: &str,
    before: Cell,
    limit: usize,
    daily: bool,
) -> Result<Option<Value>> {
    let (sql, cursor_key) = history_query(daily);
    let mut stmt = db.prepare(sql)?;
    let mut rows = stmt.query(params![market, id, before, limit + 1])?;
    let mut items = Vec::new();
    let mut cursor = Value::Null;
    while let Some(row) = rows.next()? {
        if items.len() == limit {
            let Some(v) = items.last().and_then(|r: &Value| r.get(cursor_key)) else {
                return Ok(None);
            };
            cursor = v.clone();
            break;
        }
        let Some(v) = read_json(row.get_ref(0)?) else {
            return Ok(None);
        };
        items.push(v);
    }
    let mut result = json!({"items":items,"next_before":cursor});
    if daily {
        let status=db.query_row(PLAN_DAY_STATUS,params![market,id],
            |r|Ok(json!({"expected_day":r.get::<_,Option<String>>(0)?,"checked_at":r.get::<_,Option<String>>(1)?,"error":r.get::<_,Option<String>>(2)?}))).optional()?;
        result["status"] = status.unwrap_or(Value::Null);
    }
    Ok(Some(result))
}

pub enum Detail<'a> {
    Plan,
    Fill,
    Daily(&'a str, usize),
    Bars(i64, usize),
    References(bool),
}

pub fn detail(
    path: &std::path::Path,
    market: &str,
    id: &str,
    request: Detail<'_>,
) -> Result<Option<Value>> {
    let mut db = crate::review::reader(path)?;
    let tx = db.transaction()?;
    match request {
        Detail::Fill => {
            let found=tx.query_row("SELECT value FROM ledger_fills WHERE id=(SELECT COALESCE(alias_of,id) FROM ledger_fills WHERE market=? AND id=?)",params![market,id],|r|Ok(read_json(r.get_ref(0)?))).optional()?;
            match found {
                None => Ok(Some(Value::Null)),
                Some(None) => Ok(None),
                Some(Some(record)) => fill_view(&tx, record),
            }
        }
        Detail::References(is_fill) => {
            let (key, exists, lookup) = reference_queries(is_fill);
            let canonical: Option<String> = tx
                .query_row(exists, params![market, id], |r| r.get(0))
                .optional()?;
            let Some(canonical) = canonical else {
                return Ok(Some(Value::Null));
            };
            let mut stmt = tx.prepare(lookup)?;
            let rows = stmt.query_map(params![market, key, canonical], |r| {
                Ok(json!({"kind":r.get::<_,String>(0)?,"day":r.get::<_,String>(1)?}))
            })?;
            Ok(Some(json!({"items":rows.collect::<Result<Vec<_>>>()?})))
        }
        request => {
            let Some(mut record) = plan(&tx, market, id)? else {
                return Ok(None);
            };
            if record.is_null() {
                return Ok(Some(record));
            }
            match request {
                Detail::Daily(before, limit) => {
                    history_page(&tx, market, id, Cell::from(before.to_owned()), limit, true)
                }
                Detail::Bars(before, limit) => {
                    history_page(&tx, market, id, Cell::from(before), limit, false)
                }
                Detail::Plan => {
                    let Some(symbol) = record["symbol"].as_str() else {
                        return Ok(None);
                    };
                    let mut stmt = tx.prepare(PLAN_FILL_IDS)?;
                    let rows =
                        stmt.query_map(params![market, symbol, id], |r| r.get::<_, String>(0))?;
                    record["fill_ids"] = Value::from(rows.collect::<Result<Vec<_>>>()?);
                    let args = [market.to_owned().into(), id.to_owned().into()];
                    for (key, sql) in PLAN_LATEST {
                        let Some(mut items) = values(&tx, sql, &args)? else {
                            return Ok(None);
                        };
                        record[key] = items.pop().unwrap_or(Value::Null);
                    }
                    Ok(Some(record))
                }
                _ => unreachable!(),
            }
        }
    }
}

pub fn schema_statements() -> impl Iterator<Item = &'static str> {
    include_str!("ledger_schema.sql")
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
pub fn ensure_schema(db: &mut rusqlite::Connection) -> rusqlite::Result<()> {
    if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name='plan_fill_runs_symbol')", [], |r|r.get::<_,bool>(0))?{return Ok(())}
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for sql in schema_statements() {
        tx.execute(sql, [])?;
    }
    tx.commit()
}
