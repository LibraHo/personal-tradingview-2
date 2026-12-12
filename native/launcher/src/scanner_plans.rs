//! Canonical plan authoring requests and immutable copies. Validate before writing
//! and allocate the next revision in the transaction shared with authorization.
use crate::{
    http_reply::Reply,
    legacy_json::{encode, stored, Encoding},
};
use indexmap::IndexMap;
use rusqlite::{params, types::Value as Cell, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value};
use std::sync::OnceLock;

type Object = IndexMap<String, Box<RawValue>>;
struct Catalog {
    base: Value,
    descriptions: Value,
}
fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| Catalog {
        base: serde_json::from_str(include_str!("../../../app/scan_catalog.json"))
            .expect("scanner catalog"),
        descriptions: serde_json::from_str::<Value>(include_str!("../../../app/tdx_formulas.json"))
            .expect("indicator catalog")["indicators"]
            .take(),
    })
}
fn one() -> u16 {
    1
}
fn everything() -> String {
    "all".into()
}
fn current() -> String {
    "current".into()
}
fn daily() -> Vec<String> {
    vec!["1d".into()]
}
fn name() -> String {
    "新扫描方案".into()
}
fn live() -> bool {
    true
}
fn all() -> Box<RawValue> {
    RawValue::from_string(r#"{"kind":"all"}"#.into()).unwrap()
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Numeric {
    Integer(i32),
    Decimal(f64),
}
fn decimal<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Numeric, D::Error> {
    Ok(Numeric::Decimal(f64::deserialize(d)?))
}
fn six() -> Numeric {
    Numeric::Integer(6)
}
fn scale() -> Numeric {
    Numeric::Integer(1)
}
impl Numeric {
    fn get(&self) -> f64 {
        match self {
            Self::Integer(i) => *i as f64,
            Self::Decimal(n) => *n,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Operand {
    name: String,
    #[serde(default)]
    line: String,
    #[serde(default)]
    params: IndexMap<String, f64>,
    #[serde(default = "six", deserialize_with = "decimal")]
    value: Numeric,
    #[serde(default = "scale", deserialize_with = "decimal")]
    scale: Numeric,
    #[serde(default)]
    offset: u16,
}
#[derive(Deserialize, Serialize)]
struct Rule {
    #[serde(default)]
    name: String,
    left: Operand,
    op: String,
    right: Operand,
    period: Option<String>,
    #[serde(default)]
    offset: u16,
    #[serde(default = "current")]
    temporal: String,
    #[serde(default = "one")]
    window: u16,
    #[serde(default = "one")]
    min_count: u16,
    max_count: Option<u16>,
}
#[derive(Deserialize, Serialize)]
struct Plan {
    #[serde(default = "name")]
    name: String,
    rules: Vec<Rule>,
    #[serde(default = "daily")]
    periods: Vec<String>,
    #[serde(default = "everything")]
    join: String,
    #[serde(default = "one")]
    lookback: u16,
    #[serde(default = "live")]
    live: bool,
    #[serde(default = "all")]
    scope: Box<RawValue>,
}
fn includes(values: &Value, key: &str) -> bool {
    values
        .as_array()
        .is_some_and(|v| v.iter().any(|x| x.as_str() == Some(key)))
}
impl Plan {
    // Field-level errors include Pydantic's detailed input locations. Forward these
    // before any mutation so embedded clients receive the same errors.
    fn schema(&self) -> bool {
        self.name.chars().count() <= 100
            && (1..=12).contains(&self.rules.len())
            && (1..=10).contains(&self.periods.len())
            && (1..=50).contains(&self.lookback)
            && self.scope.get().starts_with('{')
            && self.rules.iter().all(|r| {
                r.name.chars().count() <= 100
                    && r.offset <= 250
                    && (1..=250).contains(&r.min_count)
                    && (1..=250).contains(&r.window)
                    && r.max_count.is_none_or(|n| (1..=250).contains(&n))
                    && r.left.offset <= 250
                    && r.right.offset <= 250
            })
    }
    fn validate(&self) -> Result<(), String> {
        let catalog = catalog();
        let periods = &catalog.base["periods"];
        let scope: Value =
            serde_json::from_str(self.scope.get()).map_err(|_| "市场须为 US 或 CN")?;
        let market = &scope["market"];
        if !market.is_null() && !matches!(market.as_str(), Some("US" | "CN")) {
            return Err("市场须为 US 或 CN".into());
        }
        if self.periods.iter().any(|p| !includes(periods, p)) {
            return Err("周期无效".into());
        }
        if !matches!(self.join.as_str(), "all" | "any") {
            return Err("组合无效".into());
        }
        for rule in &self.rules {
            if !includes(&catalog.base["operators"], &rule.op) {
                return Err("比较方式无效".into());
            }
            if rule
                .period
                .as_ref()
                .is_some_and(|p| !p.is_empty() && !includes(periods, p))
            {
                return Err("条件周期无效".into());
            }
            if !matches!(
                rule.temporal.as_str(),
                "current" | "all" | "any" | "count" | "streak"
            ) {
                return Err("历史条件类型无效".into());
            }
            if rule.max_count.is_some_and(|max| rule.min_count > max) {
                return Err("次数上限无效".into());
            }
            if rule.temporal == "count" && rule.min_count > rule.window {
                return Err("次数不能超过窗口".into());
            }
            for operand in [&rule.left, &rule.right] {
                let item = &catalog.descriptions[&operand.name];
                let base = &catalog.base["lines"][&operand.name];
                if item.is_null() && base.is_null() {
                    return Err("指标无效".into());
                }
                if operand.name != "NUMBER"
                    && !includes(base, &operand.line)
                    && item["outputs"][&operand.line].is_null()
                {
                    return Err("输出线无效".into());
                }
                if !item["market"].is_null() && !market.is_null() && *market != item["market"] {
                    return Err(format!(
                        "{}仅适用于沪深A股",
                        item["label"].as_str().unwrap_or("")
                    ));
                }
                if let Some(required) = item["period"].as_str() {
                    let selected = rule
                        .period
                        .as_ref()
                        .filter(|p| !p.is_empty())
                        .map(std::slice::from_ref)
                        .unwrap_or(&self.periods);
                    if selected.iter().any(|p| p != required) {
                        let label = match required {
                            "60m" => "1小时",
                            "120m" => "2小时",
                            "1d" => "日线",
                            p => p,
                        };
                        return Err(format!(
                            "{}仅适用于{label}周期",
                            item["label"].as_str().unwrap_or("")
                        ));
                    }
                }
                if operand.params.iter().any(|(k, v)| {
                    !v.is_finite() || *v <= 0. || *v > 500. || k != "stddev" && v.fract() != 0.
                }) {
                    return Err("指标参数无效".into());
                }
                if operand.name == "NUMBER" && !operand.value.get().is_finite() {
                    return Err("数值无效".into());
                }
                if !(operand.scale.get().abs() <= 100000.) {
                    return Err("倍数无效".into());
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn watch_plan(raw: &RawValue, symbol: &str) -> Option<Box<RawValue>> {
    let shape: Value = serde_json::from_str(raw.get()).ok()?;
    if shape["rules"]
        .as_array()?
        .iter()
        .any(|rule| !rule.is_object() || !rule["left"].is_object() || !rule["right"].is_object())
    {
        return None;
    }
    let plan: Plan = serde_json::from_str(raw.get()).ok()?;
    if !plan.schema() {
        return None;
    }
    let mut plan = plan;
    let market = if symbol.starts_with("US.") {
        "US"
    } else {
        "CN"
    };
    // The validated plan is part of the V1 request digest. Preserve its key order.
    let scope = IndexMap::from([
        ("kind", raw_value(&"symbols")),
        ("symbols", raw_value(&[symbol])),
        ("market", raw_value(&market)),
        ("selection", raw_value(&"watch")),
    ]);
    plan.scope = raw_value(&scope);
    plan.validate().ok()?;
    Some(raw_value(&plan))
}

pub enum Edit {
    Create,
    Update(String),
    Copy(String),
}
impl Edit {
    pub fn needs_body(&self) -> bool {
        !matches!(self, Self::Copy(_))
    }
    pub fn apply(&self, db: &Connection, body: &[u8]) -> rusqlite::Result<Option<Reply>> {
        let (mut fields, version) = match self {
            Self::Copy(id) => {
                let Some(raw) = record(db, id)? else {
                    return Ok(Some(Reply::detail(404, "记录不存在")));
                };
                let Some(raw) = stored(raw, false) else {
                    return Ok(None);
                };
                let (Ok(def), Ok(mut fields)) = (
                    serde_json::from_str::<Plan>(&raw),
                    serde_json::from_str::<Object>(&raw),
                ) else {
                    return Ok(None);
                };
                // Old, loosely typed plans use the compatibility validator, which
                // also preserves their extra fields and historic error messages.
                // Copy validates stored JSON directly in V1, without filling a
                // missing NUMBER.value from the request model's default.
                let explicit_numbers = def.rules.iter().all(|rule| {
                    [&rule.left, &rule.right]
                        .iter()
                        .all(|op| op.name != "NUMBER" || matches!(op.value, Numeric::Decimal(_)))
                });
                if !explicit_numbers || !fields.contains_key("periods") || !def.schema() {
                    return Ok(None);
                }
                if let Err(message) = def.validate() {
                    return Ok(Some(Reply::detail(422, &message)));
                }
                let name = match fields.get("name") {
                    Some(v) => match serde_json::from_str::<String>(v.get()) {
                        Ok(s) => s,
                        Err(_) => return Ok(None),
                    },
                    None => String::new(),
                };
                fields.insert("name".into(), raw_value(&(name + " 副本")));
                (fields, 1)
            }
            _ => {
                let Ok(def) = serde_json::from_slice::<Plan>(body) else {
                    return Ok(None);
                };
                if !def.schema() {
                    return Ok(None);
                }
                if let Err(message) = def.validate() {
                    return Ok(Some(Reply::detail(422, &message)));
                }
                let version = if let Self::Update(id) = self {
                    let Some(raw) = record(db, id)? else {
                        return Ok(Some(Reply::detail(404, "记录不存在")));
                    };
                    let Some(next) = stored(raw, false)
                        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                        .and_then(|v| v["version"].as_i64())
                        .and_then(|v| v.checked_add(1))
                    else {
                        return Ok(None);
                    };
                    next
                } else {
                    1
                };
                let fields = serde_json::from_str(raw_value(&def).get())
                    .expect("normalized scan plan object");
                (fields, version)
            }
        };
        let id = if let Self::Update(id) = self {
            id.clone()
        } else {
            nas_market_trading::uuid_hex()
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?
        };
        let updated = crate::trade_http::now();
        fields.insert("id".into(), raw_value(&id));
        fields.insert("version".into(), raw_value(&version));
        fields.insert("updated".into(), raw_value(&updated));
        let raw = raw_value(&fields);
        let mut persisted = String::new();
        let mut json = String::new();
        if encode(&raw, &mut persisted, 0, Encoding::Workspace).is_none()
            || encode(&raw, &mut json, 0, Encoding::SettingResponse).is_none()
        {
            return Ok(None);
        }
        db.execute(
            "INSERT OR REPLACE INTO scan_plans VALUES(?,?,?,?)",
            params![id, version, persisted, updated],
        )?;
        Ok(Some(Reply { code: 200, json }))
    }
}
fn raw_value(v: &impl Serialize) -> Box<RawValue> {
    serde_json::value::to_raw_value(v).expect("serializable plan field")
}
fn record(db: &Connection, id: &str) -> rusqlite::Result<Option<Cell>> {
    db.query_row("SELECT payload FROM scan_plans WHERE id=?", [id], |r| {
        r.get(0)
    })
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    const BODY:&[u8]=br#"{"rules":[{"op":"gt","left":{"name":"PRICE","line":"close"},"right":{"name":"NUMBER"}}]}"#;

    #[test]
    fn updates_serialize_revisions_and_copy_holds_its_source_snapshot() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let open = || Connection::open(file.path()).unwrap();
        let db = open();
        db.execute_batch("CREATE TABLE scan_plans(id TEXT PRIMARY KEY,version INTEGER,payload TEXT,updated REAL)").unwrap();
        let first = Edit::Create.apply(&db, BODY).unwrap().unwrap();
        let first: Value = serde_json::from_str(&first.json).unwrap();
        let id = first["id"].as_str().unwrap().to_owned();
        const N: usize = 8;
        let gate = Arc::new(Barrier::new(N));
        let mut threads = Vec::new();
        for _ in 0..N {
            let mut db = open();
            let gate = gate.clone();
            let id = id.clone();
            threads.push(std::thread::spawn(move || {
                gate.wait();
                let tx = db
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .unwrap();
                let response = Edit::Update(id).apply(&tx, BODY).unwrap().unwrap();
                tx.commit().unwrap();
                serde_json::from_str::<Value>(&response.json).unwrap()["version"]
                    .as_i64()
                    .unwrap()
            }));
        }
        let mut versions: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        versions.sort_unstable();
        assert_eq!(versions, (2..=9).collect::<Vec<i64>>());
        let reply = Edit::Copy(id).apply(&db, &[]).unwrap().unwrap();
        let copy: Value = serde_json::from_str(&reply.json).unwrap();
        assert_eq!(copy["version"], 1);
        assert_eq!(copy["rules"], first["rules"]);
        assert_ne!(copy["id"], first["id"]);
        assert_eq!(copy["name"], "新扫描方案 副本");
    }
}
