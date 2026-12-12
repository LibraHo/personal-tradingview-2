//! Browser and authenticated journal endpoints use the same V1 validation contract.
//! Validate after authorization, before schema initialization or a write transaction.
use crate::{
    http_reply::{boolean, Reply},
    ledger_routes::Route as Ledger,
    review_routes::Route,
};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{json, Value};
use std::borrow::Cow;

pub(super) type Query<'a> = IndexMap<Cow<'a, str>, Cow<'a, str>>;

#[derive(Serialize)]
struct Issue {
    #[serde(rename = "type")]
    kind: &'static str,
    loc: Value,
    msg: String,
    input: Value,
    #[serde(skip_serializing_if = "Value::is_null")]
    ctx: Value,
}

#[derive(Default)]
pub(super) struct Validation {
    issues: Vec<Issue>,
}
impl Validation {
    pub fn finish(self) -> Result<(), Reply> {
        if self.issues.is_empty() {
            return Ok(());
        }
        #[derive(Serialize)]
        struct Errors {
            detail: Vec<Issue>,
        }
        Err(Reply {
            code: 422,
            json: serde_json::to_string(&Errors {
                detail: self.issues,
            })
            .expect("JSON validation errors"),
        })
    }
    pub fn push(
        &mut self,
        kind: &'static str,
        loc: Value,
        msg: impl Into<String>,
        input: &Value,
        ctx: Value,
    ) {
        self.issues.push(Issue {
            kind,
            loc,
            msg: msg.into(),
            input: input.clone(),
            ctx,
        });
    }
    pub fn missing(&mut self, loc: Value, input: &Value) {
        self.push("missing", loc, "Field required", input, Value::Null)
    }
    fn choice(&mut self, fields: &Query, key: &str, choices: [&str; 2], required: bool) {
        let loc = json!(["query", key]);
        match fields.get(key) {
            Some(s) if !choices.contains(&s.as_ref()) => {
                let expected = format!("'{}' or '{}'", choices[0], choices[1]);
                self.push(
                    "literal_error",
                    loc,
                    format!("Input should be {expected}"),
                    &json!(s),
                    json!({"expected":expected}),
                );
            }
            None if required => self.missing(loc, &Value::Null),
            _ => (),
        }
    }
    pub fn market(&mut self, fields: &Query) {
        self.choice(fields, "market", ["CN", "US"], true)
    }
    fn identifier(&mut self, fields: &Query, key: &str, required: bool) {
        let loc = json!(["query", key]);
        match fields.get(key) {
            Some(id)
                if id.len() != 32
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')) =>
            {
                let pattern = "^[a-f0-9]{32}$";
                self.push(
                    "string_pattern_mismatch",
                    loc,
                    format!("String should match pattern '{pattern}'"),
                    &json!(id),
                    json!({"pattern":pattern}),
                );
            }
            None if required => self.missing(loc, &Value::Null),
            _ => (),
        }
    }
    // None preserves the compatibility handler for numbers outside SQLite's
    // range. Ordinary coercions return a canonical integer or a field error.
    pub fn integer(
        &mut self,
        loc: Value,
        input: &Value,
        minimum: i64,
        strict: bool,
        maximum: Option<i64>,
    ) -> Option<Option<i64>> {
        let n = match input {
            Value::String(raw) => {
                let s = raw.trim();
                if s.len() > 4096 || s.contains('_') || !s.is_ascii() {
                    return None;
                }
                let s = match s.split_once('.') {
                    Some((whole, fraction))
                        if !fraction.is_empty() && fraction.bytes().all(|c| c == b'0') =>
                    {
                        whole
                    }
                    _ => s,
                };
                match s.parse::<i64>() {
                    Ok(n) => n,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::num::IntErrorKind::PosOverflow
                                | std::num::IntErrorKind::NegOverflow
                        ) =>
                    {
                        return None
                    }
                    Err(_) => {
                        self.push(
                            "int_parsing",
                            loc,
                            "Input should be a valid integer, unable to parse string as an integer",
                            input,
                            Value::Null,
                        );
                        return Some(None);
                    }
                }
            }
            Value::Number(n) => {
                if let Some(n) = n.as_i64() {
                    n
                } else {
                    let v = n.as_f64()?;
                    if v.abs() >= 9_007_199_254_740_992. {
                        return None;
                    }
                    if v.fract() != 0. {
                        self.push(
                            "int_from_float",
                            loc,
                            "Input should be a valid integer, got a number with a fractional part",
                            input,
                            Value::Null,
                        );
                        return Some(None);
                    }
                    v as i64
                }
            }
            Value::Bool(v) => i64::from(*v),
            _ => {
                self.push(
                    "int_type",
                    loc,
                    "Input should be a valid integer",
                    input,
                    Value::Null,
                );
                return Some(None);
            }
        };
        if strict && n <= minimum {
            self.push(
                "greater_than",
                loc,
                format!("Input should be greater than {minimum}"),
                input,
                json!({"gt":minimum}),
            );
        } else if n < minimum {
            self.push(
                "greater_than_equal",
                loc,
                format!("Input should be greater than or equal to {minimum}"),
                input,
                json!({"ge":minimum}),
            );
        } else if let Some(max) = maximum.filter(|max| n > *max) {
            self.push(
                "less_than_equal",
                loc,
                format!("Input should be less than or equal to {max}"),
                input,
                json!({"le":max}),
            );
        } else {
            return Some(Some(n));
        }
        Some(None)
    }
    pub fn flag(&mut self, loc: Value, v: &Value) -> Option<bool> {
        match v {
            Value::Bool(b) => return Some(*b),
            Value::String(s) => {
                if let Some(b) = boolean(s) {
                    return Some(b);
                }
            }
            Value::Number(n) if n.as_f64() == Some(1.) => return Some(true),
            Value::Number(n) if n.as_f64() == Some(0.) => return Some(false),
            Value::Number(n) if n.as_f64().is_some_and(|v| v.fract() == 0.) => (),
            _ => {
                self.push(
                    "bool_type",
                    loc,
                    "Input should be a valid boolean",
                    v,
                    Value::Null,
                );
                return None;
            }
        }
        self.push(
            "bool_parsing",
            loc,
            "Input should be a valid boolean, unable to interpret input",
            v,
            Value::Null,
        );
        None
    }
    fn page_number(
        &mut self,
        fields: &mut Query,
        key: &str,
        min: i64,
        max: Option<i64>,
    ) -> Option<()> {
        if let Some(raw) = fields.get_mut(key) {
            if let Some(n) = self.integer(
                json!(["query", key]),
                &json!(raw.as_ref()),
                min,
                key == "before",
                max,
            )? {
                *raw = Cow::Owned(n.to_string());
            }
        }
        Some(())
    }
    fn before_date(&mut self, fields: &Query) -> Option<()> {
        let Some(value) = fields.get("before") else {
            return Some(());
        };
        let raw = value.as_ref();
        // A datetime or Unix timestamp may also coerce to a date. Do not
        // classify it as malformed based on a shortened date prefix.
        if raw.len() != 10 || !raw.is_ascii() || &raw[4..5] != "-" || &raw[7..8] != "-" {
            return None;
        }
        let y = raw[..4].parse::<i32>().ok()?;
        let m = raw[5..7].parse::<u32>().ok()?;
        let d = raw[8..].parse::<u32>().ok()?;
        if y < 1 || format!("{y:04}-{m:02}-{d:02}") != raw {
            return None;
        }
        if chrono::NaiveDate::from_ymd_opt(y, m, d).is_none() {
            let reason = if (1..=12).contains(&m) {
                "day value is outside expected range"
            } else {
                "month value is outside expected range of 1-12"
            };
            self.push(
                "date_from_datetime_parsing",
                json!(["query", "before"]),
                format!("Input should be a valid date or datetime, {reason}"),
                &json!(raw),
                json!({"error":reason}),
            );
        }
        Some(())
    }
}

pub(super) fn read(route: &Route, fields: &mut Query) -> Option<Result<(), Reply>> {
    let mut check = Validation::default();
    check.market(fields);
    match route {
        Route::Dashboard if !fields.contains_key("day") => {
            check.missing(json!(["query", "day"]), &Value::Null)
        }
        Route::Rules => {
            if let Some(active) = fields.get("active") {
                check.flag(json!(["query", "active"]), &json!(active));
            }
        }
        Route::Days => check.page_number(fields, "limit", 1, Some(100))?,
        Route::Ledger(ledger) => match ledger {
            Ledger::Book => {
                check.page_number(fields, "limit", 1, Some(1000))?;
                check.page_number(fields, "offset", 0, None)?;
                check.choice(fields, "kind", ["stock", "option"], false);
            }
            Ledger::Links => {
                check.choice(fields, "kind", ["plan", "fill"], true);
                check.identifier(fields, "id", true)
            }
            Ledger::Bars(_) | Ledger::Daily(_) => {
                if matches!(ledger, Ledger::Bars(_)) {
                    check.page_number(fields, "before", 0, None)?
                } else {
                    check.before_date(fields)?
                }
                check.page_number(fields, "limit", 1, Some(365))?
            }
            Ledger::AutofillHistory => check.identifier(fields, "request_id", false),
            _ => (),
        },
        _ => (),
    }
    Some(check.finish())
}
