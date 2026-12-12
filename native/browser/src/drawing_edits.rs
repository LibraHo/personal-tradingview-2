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

fn multi(tool: &str) -> bool {
    matches!(tool, "multiBottom" | "multiTop")
}

// Patterns may extend beyond the visible grid. Match Math.round, including
// negative half-steps, before extrapolating from the corresponding edge.
fn anchor_time(d: &Value) -> Option<f64> {
    if let Some(t) = d["time"].as_f64() {
        return Some(t);
    }
    let grid = &d["grid"];
    let x = grid["logical"].as_f64()?;
    let i = x.floor() + if x - x.floor() >= 0.5 { 1. } else { 0. };
    let step = grid["step"].as_f64()?;
    if i < 0. {
        Some(grid["first"].as_f64()? + i * step)
    } else {
        Some(grid["last"].as_f64()? + (i - grid["lastIndex"].as_f64()?) * step)
    }
}

fn click(d: &Value) -> Option<Value> {
    let tool = string(&d["tool"]);
    let raw = d["price"].as_f64()?;
    if raw <= 0. {
        return None;
    }
    // The host supplies Number.toFixed output to retain exact decimal ties.
    let price = d["rounded"].as_f64()?;
    if tool == "horizontal" {
        return Some(json!({"action":"horizontal","price":price}));
    }
    let pattern = multi(tool) || matches!(tool, "doubleBottom" | "doubleTop" | "flag");
    let measure = matches!(tool, "measureTime" | "measurePrice");
    let time = if pattern {
        anchor_time(d)?
    } else {
        d["time"].as_f64()?
    };
    // Trend/Fib accept synthetic times and tiny positive prices rounded to 0.
    if (pattern || measure) && (time <= 0. || time > 4_102_444_800. || price <= 0.) {
        return None;
    }
    let point = json!({"time":time,"price":price});
    if pattern {
        if d["lastTime"].as_f64().is_some_and(|last| time <= last) {
            return Some(json!({"action":"issue","message":"请从左到右选择不同 K 线上的锚点"}));
        }
        let finish = !multi(tool) && d["count"] == 4;
        return Some(json!({"action":"anchor","point":point,"finish":finish}));
    }
    if !measure && !matches!(tool, "trend" | "fib") {
        return None;
    }
    let start = &d["start"];
    if start.is_null() {
        return Some(json!({"action":"start","point":point}));
    }
    let t = start["time"].as_f64()?;
    let p = start["price"].as_f64()?;
    if measure {
        let (axis, end_time, end_price) = if tool == "measureTime" {
            ("horizontal", time, p)
        } else {
            ("vertical", t, price)
        };
        // Returning to the start collapses the preview without committing it.
        if d["preview"] != true && t == end_time && p == end_price {
            return None;
        }
        return Some(
            json!({"action":"measure","axis":axis,"end":{"time":end_time,"price":end_price}}),
        );
    }
    (time != t).then(|| json!({"action":tool,"end":point}))
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "copy" => json!(items(&d["matches"]).iter().position(|m| m == true)),
        "delete" => json!(items(&d["matches"])
            .iter()
            .enumerate()
            .filter_map(|(i, m)| (m != true).then_some(i))
            .collect::<Vec<_>>()),
        "click" => click(d).unwrap_or(Value::Null),
        "can_finish" => {
            let n = d["count"].as_u64().unwrap_or_default();
            json!(multi(string(&d["tool"])) && n >= 5 && n % 2 == 1)
        }
        "paste" => paste(d),
        "shift" => shifted(d),
        "save" | "visibility" | "undo" => history(d),
        _ => Value::Null,
    }
}
