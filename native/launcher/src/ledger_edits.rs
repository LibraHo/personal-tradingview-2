//! Native trade journal edits. External trade commands never enter these routes.
use crate::{
    http_reply::Reply,
    legacy_json::{self, Encoding},
    review_routes::json_reply,
};
use hyper::Method;
use nas_market_storage::{
    ledger,
    ledger_fills::{self, Change},
    ledger_plans,
    review::RuleResult,
};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::path::Path;

pub enum Edit {
    DeletePlan(String),
    Link {
        plan: String,
        fill: String,
        unlink: bool,
    },
    Review(String),
    Reconcile,
}
impl Edit {
    pub fn parse(method: &Method, path: &str) -> Option<Self> {
        let rest = path.strip_prefix("ledger/")?;
        let parts: Vec<_> = rest.split('/').collect();
        if parts.contains(&"") {
            return None;
        }
        match (method, parts.as_slice()) {
            (&Method::DELETE, ["plans", id]) => Some(Self::DeletePlan((*id).into())),
            (&Method::PUT | &Method::DELETE, ["plans", plan, "fills", fill]) => Some(Self::Link {
                plan: (*plan).into(),
                fill: (*fill).into(),
                unlink: method == Method::DELETE,
            }),
            (&Method::PUT, ["fills", id, "review"]) => Some(Self::Review((*id).into())),
            (&Method::POST, ["reconcile"]) => Some(Self::Reconcile),
            _ => None,
        }
    }
    pub fn needs_body(&self) -> bool {
        !matches!(self, Self::DeletePlan(_))
    }
}
fn text(value: &Value, max: usize) -> Option<&str> {
    let s = value.as_str()?.trim();
    (1..=max).contains(&s.chars().count()).then_some(s)
}
fn revision(data: &Map<String, Value>) -> Option<i64> {
    data.get("revision")?
        .as_i64()
        .filter(|n| (1..i64::MAX).contains(n))
}
fn review(raw: &Map<String, Value>) -> Option<Value> {
    if raw.keys().any(|k| {
        !matches!(
            k.as_str(),
            "execution"
                | "quality"
                | "note"
                | "revision"
                | "group_ids"
                | "group_revisions"
                | "plan_id"
        )
    }) {
        return None;
    }
    let note = match raw.get("note") {
        None => "",
        Some(v) => v
            .as_str()
            .map(str::trim)
            .filter(|s| s.chars().count() <= 5000)?,
    };
    let mut data = json!({"execution":text(raw.get("execution")?,2000)?,"quality":text(raw.get("quality")?,2000)?,"note":note,"revision":revision(raw)?,"group_revisions":{}});
    if let Some(v) = raw.get("plan_id") {
        data["plan_id"] = if v.is_null() {
            Value::Null
        } else {
            Value::from(
                v.as_str()
                    .map(str::trim)
                    .filter(|s| s.chars().count() <= 32)?,
            )
        };
    }
    if let Some(ids) = raw.get("group_ids") {
        let ids = ids
            .as_array()
            .filter(|v| v.len() <= 100)?
            .iter()
            .map(|v| text(v, 128))
            .collect::<Option<Vec<_>>>()?;
        data["group_ids"] = Value::from(ids);
    }
    if let Some(revisions) = raw.get("group_revisions") {
        let revisions = revisions.as_object().filter(|v| v.len() <= 100)?;
        for (k, v) in revisions {
            let k = k.trim();
            if !(1..=128).contains(&k.chars().count()) {
                return None;
            }
            data["group_revisions"][k] = Value::from(v.as_i64()?);
        }
    }
    Some(data)
}
// serde_json's map orders keys like json.dumps(sort_keys=True); use the original float notation.
fn canonical(value: &Value) -> Result<String, ()> {
    let raw = serde_json::value::to_raw_value(value).map_err(|_| ())?;
    let mut out = String::new();
    legacy_json::encode(&raw, &mut out, 0, Encoding::ThemeResponse).ok_or(())?;
    Ok(out)
}
fn outcome(result: RuleResult) -> Option<Reply> {
    match result {
        RuleResult::Legacy => None,
        RuleResult::Invalid(code, msg) => Some(Reply::detail(code, msg)),
        RuleResult::Saved(data) => Some(json_reply(&data)),
    }
}
impl Edit {
    pub fn run(
        &self,
        path: &Path,
        db: &mut Connection,
        market: &str,
        wire: &[u8],
    ) -> Option<rusqlite::Result<Option<Reply>>> {
        if let Self::DeletePlan(id) = self {
            return Some(
                ledger::ensure_schema(db)
                    .and_then(|_| ledger_plans::delete(path, market, id))
                    .map(outcome),
            );
        }
        let data: Map<String, Value> = serde_json::from_slice(wire).ok()?;
        let payload;
        let op = match self {
            Self::Reconcile => {
                if data.len() != 2 {
                    return None;
                }
                let manual = text(data.get("manual_id")?, 128)?;
                let broker = text(
                    data.get("broker_fill_id")
                        .or_else(|| data.get("opend_id"))?,
                    128,
                )?;
                Change::Reconcile { manual, broker }
            }
            Self::Link { plan, fill, unlink } => {
                if data.len() != 1 {
                    return None;
                }
                Change::Link {
                    plan,
                    fill,
                    revision: revision(&data)?,
                    unlink: *unlink,
                }
            }
            Self::Review(fill) => {
                payload = canonical(&review(&data)?).ok()?;
                Change::Review {
                    fill,
                    body: &payload,
                }
            }
            _ => unreachable!(),
        };
        Some(
            ledger::ensure_schema(db)
                .and_then(|_| {
                    ledger_fills::change(
                        path,
                        market,
                        op,
                        || nas_market_trading::uuid_hex().map_err(|_| ()),
                        canonical,
                    )
                })
                .map(|attempt| attempt.ok().and_then(outcome)),
        )
    }
}
