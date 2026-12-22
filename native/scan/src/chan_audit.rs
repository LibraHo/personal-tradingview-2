//! Causal cross-check for the chart's adaptive path. Indices in this module
//! refer to the original bars, not the displayed (possibly clipped) strokes.
use super::{Anchor, Row};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn position(price: f64, low: f64, high: f64) -> &'static str {
    if price > high {
        "above"
    } else if price < low {
        "below"
    } else {
        "inside"
    }
}

pub(super) fn audit(rows: &[Row], anchors: &[Anchor], report: &Value) -> Value {
    if rows.is_empty() {
        return Value::Null;
    }
    let evidence = &report["analysis"];
    let pens = &evidence["pens"];
    let zones = &evidence["centers"];
    let known: BTreeMap<_, _> = pens
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            Some((
                (p["from"].as_i64()?, p["to"].as_i64()?),
                p["known_bar"].as_i64()?,
            ))
        })
        .collect();
    let time = |i: usize| rows[i].0;
    let offset = anchors.len() - report["strokes"].as_array().map_or(0, Vec::len);
    let mut detail = Vec::new();
    for (index, z) in report["platforms"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let start = z["start"].as_u64().unwrap() as usize;
        let end = z["end"].as_u64().unwrap() as usize;
        let mut lines = Vec::new();
        for k in start..end {
            let (x, y) = (anchors[k + offset].0, anchors[k + offset + 1].0);
            let found = known.get(&(time(x), time(y)));
            lines.push(json!({"from_index":k,"to_index":k+1,
                "role":if z["clipped"]==true {"clipped"} else if k<start+3 {"core"} else {"extension"},
                "matched_known_bar":found}));
        }
        let (lo, hi) = (z["low"].as_f64().unwrap(), z["high"].as_f64().unwrap());
        let matched = zones.as_array().into_iter().flatten().position(|c| {
            c["origin_time"] == z["origin_time"] && c["low"] == z["low"] && c["high"] == z["high"]
        });
        detail.push(
            json!({"platform":index,"legs":lines,"matched_center":matched,
            "close_position":position(rows.last().unwrap().4,lo,hi)}),
        );
    }
    json!({"profile":evidence["profile"],"pens":pens,"centers":zones,"chart_centers":detail})
}
