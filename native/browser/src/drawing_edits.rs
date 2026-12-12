//! A pane has one undo snapshot, owned by React so callbacks keep the exact
//! drawing objects. The edit protocol only carries membership and coordinates.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};

fn issue(rows: &Value, added: usize) -> &'static str {
    let count = items(rows)
        .iter()
        .filter(|row| row[0] != true || row[1] != true)
        .count();
    if count + added > 100 {
        "当前周期该类型画线已达 100 个，请先删除部分对象"
    } else {
        ""
    }
}

fn history(d: &Value) -> Value {
    let mut steps = Vec::new();
    let mut write = |kind: &str, rows: &Value| {
        let error = issue(rows, 0);
        steps.push(json!({"issue":error}));
        if error.is_empty() {
            steps.push(json!({"write":kind}))
        }
    };
    match string(&d["op"]) {
        "undo" => {
            if d["available"] == true {
                for kind in ["horizontal", "trend", "fib"] {
                    write(kind, &d["rows"][kind]);
                }
                // Restoring measurements and visibility bypasses the create checks.
                steps.extend([
                    json!({"write":"measure"}),
                    json!({"write":"hidden"}),
                    json!({"clear":true}),
                    json!({"forget":true}),
                ]);
            }
        }
        "visibility" => {
            steps.extend([json!({"record":true}), json!({"write":"hidden"})]);
            if d["hidden"] == true {
                steps.push(json!({"clear":true}))
            }
        }
        _ => {
            let kind = string(&d["kind"]);
            write(kind, &d["rows"]);
            // Ordinary edits record before checking the limit. Patterns and
            // measurements check capacity before replacing the undo snapshot.
            if kind == "measure" || d["pattern"] == true {
                if steps.len() > 1 {
                    steps.insert(1, json!({"record":true}))
                }
            } else {
                steps.insert(0, json!({"record":true}))
            }
        }
    }
    Value::Array(steps)
}

fn paste(d: &Value) -> Value {
    if d["same"] != true || d["ready"] != true {
        return Value::Null;
    }
    let error = issue(&d["rows"], 1);
    if !error.is_empty() {
        return json!({"error":error});
    }
    json!({"dy":-12,"count":d["count"].as_u64().unwrap_or_default()+1})
}
fn shifted(d: &Value) -> Value {
    let prices = items(&d["prices"]);
    let first = prices.first().and_then(Value::as_f64).unwrap_or_default();
    let step = d["next"].as_f64().map_or(first * 0.005, |v| v - first);
    let offset = step * d["count"].as_f64().unwrap_or_default();
    json!(prices
        .iter()
        .map(|p| p.as_f64().unwrap_or_default() + offset)
        .collect::<Vec<_>>())
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "copy" => json!(items(&d["matches"]).iter().position(|m| m == true)),
        "delete" => json!(items(&d["matches"])
            .iter()
            .enumerate()
            .filter_map(|(i, m)| (m != true).then_some(i))
            .collect::<Vec<_>>()),
        "paste" => paste(d),
        "shift" => shifted(d),
        "save" | "visibility" | "undo" => history(d),
        _ => Value::Null,
    }
}
