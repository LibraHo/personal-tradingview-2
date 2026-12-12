//! A new plan condition inherits only the first matching chart indicator.
//! Return field choices rather than reserializing user values (key order,
//! nested objects, and JS numeric edge cases are part of the saved draft).
use crate::scan_panel::{items, string};
use serde_json::{json, Value};

fn pulse_valid(fields: &[Value], original: &Value) -> bool {
    let mut values = std::collections::HashMap::new();
    for pair in fields {
        let key = string(&pair[0]);
        let Some(n) = original.get(key).unwrap_or(&pair[1]).as_f64() else {
            return false;
        };
        if n.fract() != 0.0 || !(1.0..=2000.0).contains(&n) {
            return false;
        }
        values.insert(key, n);
    }
    [
        ("fast", "slow"),
        ("rsiFast", "rsiSlow"),
        ("mtmFast", "mtmSlow"),
    ]
    .iter()
    .all(|(a, b)| matches!((values.get(a),values.get(b)),(Some(fast),Some(slow)) if fast<slow))
}

pub(super) fn view(d: &Value) -> Value {
    if let Some(source) = d["source"].as_str() {
        return json!(items(&d["names"])
            .iter()
            .position(|name| name == source || source == "SIXPULSE" && name == "SIXPULSE_SIGNAL"));
    }

    let fields = items(&d["fields"]);
    // All six-pulse parameters revert together if one inherited period is invalid.
    let inherit = d["six"] != true || pulse_valid(fields, &d["pulse"]);
    let mut choices = Vec::with_capacity(fields.len());
    for field in fields {
        let key = string(&field[0]);
        let mut choice = "default";
        if inherit && items(&d["present"]).iter().any(|v| v == key) {
            choice = "original";
        } else if d["average"] == true {
            // Legacy multi-line MA: prefer the 20-period line, otherwise use
            // the first entry. Strings use JS includes and first UTF-16 unit.
            let use_first = match &d["periods"] {
                Value::Array(list) => !list.iter().any(|v| v.as_f64() == Some(20.)),
                Value::String(s) => !s.contains("20"),
                Value::Null => false,
                _ => return json!({"error":"original.periods?.includes is not a function"}),
            };
            if use_first && d["hasFirst"] == true {
                choice = "first"
            }
        }
        choices.push(choice);
    }
    json!({"choices":choices})
}
