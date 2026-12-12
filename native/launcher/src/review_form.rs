//! Normalize review edits before the shared revision-checked storage code.
//! Missing fields in a PATCH stay absent until after loading the saved entry.
use crate::{
    http_reply::Reply,
    ledger_edits::Edit as Ledger,
    review_edits::Edit,
    review_input::{Query, Validation},
};
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

type Fields = Map<String, Value>;

#[derive(Clone, Copy)]
enum Field {
    Revision(i64),
    Flag,
    Text(usize, usize),
    Symbols,
    Violations,
    Key,
}
use Field::*;
const DAY: &[(&str, Field)] = &[
    ("revision", Revision(0)),
    ("traded", Flag),
    ("violations", Violations),
    ("symbols", Symbols),
    ("context", Text(0, 5000)),
    ("reason", Text(0, 5000)),
    ("lesson", Text(0, 5000)),
    ("plan", Text(0, 5000)),
];
const WEEK: &[(&str, Field)] = &[
    ("revision", Revision(0)),
    ("focus_rule_id", Text(0, 64)),
    ("action", Text(0, 5000)),
    ("summary", Text(0, 5000)),
];
const SYMBOL: &[(&str, Field)] = &[
    ("symbol", Text(1, 24)),
    ("name", Text(0, 80)),
    ("note", Text(0, 2000)),
];
const RULE: &[(&str, Field)] = &[
    ("title", Text(1, 120)),
    ("active", Flag),
    ("revision", Revision(1)),
];
const LINK: &[(&str, Field)] = &[("revision", Revision(1))];
const RECONCILE: &[(&str, Field)] = &[("manual_id", Key), ("broker_fill_id", Key)];

fn schema(edit: &Edit) -> Option<&'static [(&'static str, Field)]> {
    Some(match edit {
        Edit::Entry { week: true, .. } => WEEK,
        Edit::Entry { .. } => DAY,
        Edit::Rule(None) => &RULE[..1],
        Edit::Rule(Some(_)) => RULE,
        Edit::Ledger(Ledger::Link { .. }) => LINK,
        Edit::Ledger(Ledger::Reconcile) => RECONCILE,
        _ => return None,
    })
}

fn string(
    check: &mut Validation,
    loc: Value,
    v: &Value,
    min: usize,
    max: usize,
    strip: bool,
) -> Value {
    let Some(s) = v.as_str() else {
        check.push(
            "string_type",
            loc,
            "Input should be a valid string",
            v,
            Value::Null,
        );
        return Value::Null;
    };
    let s = if strip { s.trim() } else { s };
    let n = s.chars().count();
    if n < min {
        check.push(
            "string_too_short",
            loc,
            "String should have at least 1 character",
            v,
            json!({"min_length":min}),
        );
    } else if n > max {
        check.push(
            "string_too_long",
            loc,
            format!("String should have at most {max} characters"),
            v,
            json!({"max_length":max}),
        );
    }
    json!(s)
}

fn extra(check: &mut Validation, loc: Value, input: &Value) {
    check.push(
        "extra_forbidden",
        loc,
        "Extra inputs are not permitted",
        input,
        Value::Null,
    )
}
fn invalid_object(check: &mut Validation, loc: Value, input: &Value) {
    check.push(
        "model_attributes_type",
        loc,
        "Input should be a valid dictionary or object to extract fields from",
        input,
        Value::Null,
    )
}
fn symbol(check: &mut Validation, i: usize, item: &Value) -> Value {
    let Some(object) = item.as_object() else {
        invalid_object(check, json!(["body", "symbols", i]), item);
        return Value::Null;
    };
    let mut row = json!({"name":"","note":""});
    for &(name, field) in SYMBOL {
        let loc = json!(["body", "symbols", i, name]);
        if let Text(min, max) = field {
            if let Some(value) = object.get(name) {
                row[name] = string(check, loc, value, min, max, false)
            } else if min > 0 {
                check.missing(loc, item)
            }
        }
    }
    for (name, value) in object {
        if !SYMBOL.iter().any(|(key, _)| name == key) {
            extra(check, json!(["body", "symbols", i, name]), value)
        }
    }
    row
}

fn list(check: &mut Validation, loc: Value, value: &Value, symbols: bool) -> Value {
    let Some(rows) = value.as_array() else {
        check.push(
            "list_type",
            loc,
            "Input should be a valid list",
            value,
            Value::Null,
        );
        return Value::Null;
    };
    let max = if symbols { 50 } else { 100 };
    if rows.len() > max {
        let n = rows.len();
        check.push(
            "too_long",
            loc,
            format!("List should have at most {max} items after validation, not {n}"),
            value,
            json!({"field_type":"List","max_length":max,"actual_length":n}),
        );
        return Value::Null;
    }
    Value::Array(
        rows.iter()
            .enumerate()
            .map(|(i, v)| {
                if symbols {
                    symbol(check, i, v)
                } else {
                    string(
                        check,
                        json!(["body", "violations", i]),
                        v,
                        0,
                        usize::MAX,
                        false,
                    )
                }
            })
            .collect(),
    )
}

fn validate(
    check: &mut Validation,
    fields: &[(&str, Field)],
    body: &IndexMap<String, Value>,
    agent: bool,
    partial: bool,
) -> Option<Fields> {
    let mut out = Fields::new();
    for &(key, field) in fields {
        let loc = json!(["body", key]);
        let Some(v) = body.get(key) else {
            let default = match field {
                Revision(0) if !agent => json!(0),
                Text(0, _) => json!(""),
                Symbols | Violations => json!([]),
                Flag if partial => json!(true),
                _ => {
                    check.missing(loc, &json!(body));
                    continue;
                }
            };
            if !partial {
                out.insert(key.into(), default);
            }
            continue;
        };
        let value = match field {
            Revision(min) => match check.integer(loc, v, min, false, None)? {
                Some(i64::MAX) => return None,
                Some(n) => json!(n),
                None => continue,
            },
            Flag => json!(check.flag(loc, v)),
            Text(min, max) => string(check, loc, v, min, max, false),
            Key => string(check, loc, v, 1, 128, true),
            Symbols => list(check, loc, v, true),
            Violations => list(check, loc, v, false),
        };
        out.insert(key.into(), value);
    }
    for (name, v) in body {
        if !fields.iter().any(|(key, _)| name == key) {
            extra(check, json!(["body", name]), v)
        }
    }
    Some(out)
}

pub(super) fn merged(fields: Fields) -> Option<String> {
    let mut check = Validation::default();
    let body = validate(&mut check, DAY, &fields.into_iter().collect(), true, false)?;
    check.finish().ok()?;
    Some(Value::Object(body).to_string())
}

pub(super) fn input(edit: &Edit, query: &Query, wire: &[u8]) -> Option<Result<Fields, Reply>> {
    let mut check = Validation::default();
    check.market(query);
    if !edit.needs_body() {
        return Some(check.finish().map(|_| Fields::new()));
    }
    if wire.is_empty() || wire.trim_ascii() == b"null" {
        check.missing(json!(["body"]), &Value::Null);
        return Some(check.finish().map(|_| Fields::new()));
    }
    if wire.trim_ascii_start().first() != Some(&b'{') {
        invalid_object(
            &mut check,
            json!(["body"]),
            &serde_json::from_slice(wire).ok()?,
        );
        return Some(check.finish().map(|_| Fields::new()));
    }
    let Some(fields) = schema(edit) else {
        // Plan, position and fill models have their own cross-field validators.
        // Do not suppress their errors when both query and body are invalid.
        check.finish().ok()?;
        return Some(Ok(serde_json::from_slice(wire).ok()?));
    };
    let mut body: IndexMap<String, Value> = serde_json::from_slice(wire).ok()?;
    if matches!(edit, Edit::Ledger(Ledger::Reconcile)) && !body.contains_key("broker_fill_id") {
        if let Some(old) = body.shift_remove("opend_id") {
            body.insert("broker_fill_id".into(), old);
        }
    }
    let agent = matches!(edit, Edit::Entry { agent: true, .. });
    let partial = matches!(edit, Edit::Entry { partial: true, .. });
    let normalized = validate(&mut check, fields, &body, agent, partial)?;
    Some(check.finish().map(|_| normalized))
}
