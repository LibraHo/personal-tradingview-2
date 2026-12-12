//! Restore legacy drawing buckets in saved order. String tokens come from one
//! JS table per bucket, so even lone UTF-16 surrogates compare without loss.
use crate::{
    drawing_values::{drawing_anchors, drawing_ratio},
    scan_panel::{items, string},
};
use serde_json::{json, Value};
use std::collections::HashSet;

const CAPACITY: usize = 100;
const ID_UNITS: u64 = 128;

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn valid(kind: u32, row: &Value) -> bool {
    if kind == 0 {
        return drawing_anchors(0, 0, 0., number(&row["price"]), 0., 0.);
    }
    let axis = match string(&row["axis"]) {
        "horizontal" => 1,
        "vertical" => 2,
        _ => 0,
    };
    let [t1, p1, t2, p2] = items(&row["points"]) else {
        return false;
    };
    drawing_anchors(kind, axis, number(t1), number(p1), number(t2), number(p2))
}

pub(super) fn view(d: &Value) -> Value {
    if d["op"] == "capacity" {
        return json!(CAPACITY);
    }
    let kind = match string(&d["kind"]) {
        "horizontal" => 0,
        "trend" => 1,
        "fib" => 2,
        "measure" => 3,
        _ => return json!([]),
    };
    let mut seen = HashSet::new();
    let mut keep = Vec::new();
    // Apply the cap before rejecting malformed drawings. A bad drawing still
    // reserves its ID, matching existing workspaces when the next ID repeats.
    for (i, row) in items(&d["rows"]).iter().take(CAPACITY).enumerate() {
        let Some(fallback) = row["fallback"].as_u64() else {
            continue;
        };
        let id = row["id"]
            .as_u64()
            .filter(|id| matches!(row["units"].as_u64(), Some(1..=ID_UNITS)) && !seen.contains(id))
            .unwrap_or(fallback);
        seen.insert(id);
        if !valid(kind, row) {
            continue;
        }
        let mut entry = json!({"index":i,"id":id});
        match kind {
            1 => {
                entry["extend"] = json!(match string(&row["extend"]) {
                    s @ ("left" | "right" | "both") => s,
                    _ => "none",
                })
            }
            2 => {
                if let Some(levels) = row["levels"].as_array() {
                    let positions = levels
                        .iter()
                        .enumerate()
                        .filter_map(|(n, v)| drawing_ratio(number(v)).then_some(n))
                        .collect::<Vec<_>>();
                    entry["levels"] = json!(positions);
                }
            }
            3 => entry["axis"] = row["axis"].clone(),
            _ => {}
        }
        keep.push(entry);
    }
    Value::Array(keep)
}
