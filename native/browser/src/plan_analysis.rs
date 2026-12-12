//! Map editor line names onto the numeric indicator kernel. Keep reference
//! ordering and the choice of a moving defense in one place.
use crate::{
    scan_history::truth,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

pub fn formula(d: &Value) -> Value {
    let source = string(&d["source"]);
    let line = string(&d["line"]);
    let above = matches!(string(&d["signal"]), "above" | "bullish");
    let params = &d["params"];
    let recipe = |kind: u8, periods: Value| json!({"kind":kind,"periods":periods,"above":above});
    if source == "TREND" {
        return if d["anchors"] == true {
            json!({"kind":"trend","above":d["signal"]=="above"})
        } else {
            json!({"kind":"anchors"})
        };
    }
    if source == "SIXPULSE" {
        return json!({"kind":"pulse","red":d["signal"]=="reds","levels":d["tick"].as_f64().is_some_and(|tick|tick>0.)});
    }
    if source == "PRICE" {
        return recipe(0, json!([]));
    }
    if !params.is_object() {
        return json!({"error":"指标参数 JSON 无效"});
    }
    // Coercion of imported numeric strings uses the browser's Number().
    let number = |key: &str, fallback: f64| {
        d["numbers"][key]
            .as_f64()
            .filter(|v| *v != 0.)
            .unwrap_or(fallback)
    };
    let period = number("period", 14.).max(1.);
    match source {
        "SMA" | "EMA" => {
            let (kind, prefix) = if source == "SMA" {
                (1, "MA")
            } else {
                (2, "EMA")
            };
            let standard = json!([5, 10, 20]);
            let periods = match params.get("periods") {
                Some(v) => items(v),
                None if params.get("period").is_none() => items(&standard),
                None => {
                    return if line == "main" {
                        recipe(kind, json!([period]))
                    } else {
                        Value::Null
                    }
                }
            };
            if !(1..=12).contains(&periods.len())
                || periods
                    .iter()
                    .any(|p| !matches!(p.as_u64(), Some(1..=2000)))
            {
                return json!({"error":"均线周期须为 1–2000 的整数，最多 12 条"});
            }
            periods
                .iter()
                .find(|p| format!("{prefix}{p}") == line)
                .map_or(Value::Null, |p| recipe(kind, json!([p])))
        }
        "BBI" => {
            if line != "main" {
                return Value::Null;
            }
            if !truth(&params["periods"]) {
                return recipe(3, json!([3, 6, 12, 24]));
            }
            if !params["periods"].is_array() {
                return json!({"error":"BBI 周期须为数组"});
            }
            let periods = items(&d["numbers"]["periods"])
                .iter()
                .map(|v| v.as_f64().map(|n| n.max(1.)))
                .collect::<Vec<_>>();
            recipe(3, json!(periods))
        }
        "BOLL" => {
            let kind = match line {
                "mid" => 4,
                "upper" => 5,
                "lower" => 6,
                _ => return Value::Null,
            };
            let mut result = recipe(kind, json!([period]));
            result["scale"] = json!(number("stddev", 2.));
            result
        }
        "MACD" => recipe(
            7,
            json!([
                number("fast", 12.),
                number("slow", 26.),
                number("signal", 9.)
            ]),
        ),
        "RSI" if line == "main" => recipe(8, json!([period])),
        "VWAP" if line == "main" => {
            let mut result = recipe(9, json!([]));
            result["reset"] = params["reset"].clone();
            result
        }
        _ => Value::Null,
    }
}

// Interpret the indicator kernel's status separately from its raw f64 output.
// A missing trigger price can still have a valid value and signal.
pub fn estimate_status(d: &Value) -> Value {
    let (ready, price, note) = match d["state"].as_str() {
        Some("anchors") => (false, false, "请选择趋势线"),
        Some("trend") => match d["status"].as_u64() {
            Some(0) => (false, false, "需要覆盖两个锚点及之后的 K 线"),
            Some(1) => (false, false, "趋势线超出有效价格范围"),
            _ => (true, true, "按相邻两根 K 线各自的线位判断穿越"),
        },
        Some("formula") if d["hasPrice"] == true => (true, true, "当前 K 线触发试算"),
        Some("formula") => (true, false, "当前参数下无独立触发价"),
        _ => (false, false, "历史数据不足"),
    };
    json!({"ready":ready,"price":price,"note":note})
}

pub fn pulse(d: &Value) -> Value {
    let votes = items(&d["votes"]);
    if votes.len() != 6 || votes.iter().any(Value::is_null) {
        return Value::Null;
    }
    let target = if d["red"] == true { 1 } else { 0 };
    let value = votes.iter().filter(|v| v.as_i64() == Some(target)).count();
    let price = items(&d["levels"])
        .iter()
        .find(|v| items(&v["emphasis"]).iter().any(|s| s == "条件"))
        .map(|v| &v["price"]);
    json!({"price":price,"value":value,"met":value as f64>=d["threshold"].as_f64().unwrap_or(f64::INFINITY),"bar_time":d["time"],"note":"当前 K 线转色试算"})
}

const LOW_COUNT: usize = 20;
const ATR_PERIOD: u64 = 14;

// Each set of lines shares one chart calculation and one condition id.
pub fn references(d: &Value) -> Value {
    let atr = (d["count"].as_u64().unwrap_or(0) >= ATR_PERIOD)
        .then(|| json!({"period":ATR_PERIOD}).to_string());
    json!({"lowCount":LOW_COUNT,"atr":atr,"specs":[
        {"source":"SIXPULSE","exit":false,"threshold":6,"label":"六脉六红 · 试算价"},
        {"source":"SIXPULSE","exit":true,"threshold":3,"label":"六脉三绿 · 试算价"},
        {"source":"SIXPULSE","exit":true,"threshold":6,"label":"六脉六绿 · 试算价"},
        {"source":"BOLL","lines":[["upper","布林上轨"],["mid","布林中轨"],["lower","布林下轨"]]},
        {"source":"SMA","lines":[["main","MA 均线"]],"period":true},
        {"source":"EMA","lines":[["main","EMA 均线"]],"period":true},
        {"source":"BBI","lines":[["main","BBI"]]},
        {"source":"VWAP","lines":[["main","VWAP"]]}
    ]})
}
pub fn reference_prices(d: &Value) -> Value {
    let mut rows = Vec::new();
    let mut add = |label: &str, price: f64, index: Option<usize>| {
        if price.is_finite() && price > 0. {
            rows.push(json!([label, price, index]));
        }
    };
    for (index, r) in items(&d["rows"]).iter().enumerate() {
        let Some(price) = r["price"].as_f64() else {
            continue;
        };
        let mut label = string(&r["label"]).to_owned();
        if r["line"] == true {
            label.push_str(string(&r["suffix"]));
            label.push_str(" · 当前线位");
        }
        add(&label, price, Some(index));
    }
    let lows = items(&d["lows"]);
    if lows.len() == LOW_COUNT && lows.iter().all(Value::is_number) {
        add(
            "前 20 根低点",
            lows.iter()
                .filter_map(Value::as_f64)
                .fold(f64::INFINITY, f64::min),
            None,
        );
    }
    let entry = if d["hasEntry"] == true {
        &d["entry"]
    } else {
        &d["close"]
    };
    if let (Some(entry), Some(atr)) = (entry.as_f64(), d["atr"].as_f64()) {
        add("入场参考 − 2×ATR14", entry - 2. * atr, None);
    }
    Value::Array(rows)
}
