//! Chart settings and indicator routing. Return row offsets so the host can keep
//! original parameter strings, drawing handles and identities across renders.
use crate::{
    chart_feed::long_period,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

pub(super) const PERIODS: [&str; 10] = [
    "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
];
const SLOTS: [usize; 4] = [0, 1, 2, 3];
const DEFAULT_PINS: [&str; 5] = ["5m", "15m", "60m", "1d", "1w"];
const FORMULA: &str = "EMA(C,12)-EMA(C,26)";
const PYTHON: &str = r#"fast = EMA(C, PARAMS["fast"])
slow = EMA(C, PARAMS["slow"])
macd = fast - slow
signal = EMA(macd, PARAMS["signal"])
result = {"MACD": macd, "Signal": signal, "Histogram": macd - signal}"#;

pub(super) fn period_label(p: &str) -> &str {
    match p {
        "120m" => "2小时",
        "240m" => "4小时",
        "1d" => "日线",
        "1w" => "周线",
        "1mo" => "月线",
        other => other,
    }
}

fn catalog() -> Value {
    let labels: Value = PERIODS
        .iter()
        .map(|p| (p.to_string(), json!(period_label(p))))
        .collect();
    json!({"periods":PERIODS,"slots":SLOTS,"labels":labels,
        "long":PERIODS.into_iter().filter(|p|long_period(p)).collect::<Vec<_>>(),
        "formula":FORMULA,"inputs":r#"{"fast":12,"slow":26,"signal":9}"#,
        "names":["VORTEX","CAPITAL_FLOW","CLASSIFIED_VWAP","ORB5","EMA","SMA","VWAP","BBI","BOLL","ATR","MACD","DMI","RSI","VOLUME","WMA","VWMA","DC","STOCH","CCI","WR","ROC","MOM","OBV","CMF"]})
}

fn selection(d: &Value) -> Value {
    let pins = d["op"] == "pins";
    let options = if d["axis"] == "charts" {
        json!(SLOTS)
    } else {
        json!(PERIODS)
    };
    let Some(selected) = d["selected"].as_array() else {
        return if pins { json!(DEFAULT_PINS) } else { options };
    };
    let target = &d["target"];
    // Scope removal preserves saved ordering. Pins are always normalized.
    let next: Vec<_> = if !pins && selected.contains(target) {
        selected.iter().filter(|v| *v != target).collect()
    } else {
        items(&options)
            .iter()
            .filter(|v| selected.contains(v) ^ (*v == target))
            .collect()
    };
    json!(next)
}

fn policy(d: &Value) -> Value {
    let name = string(&d["name"]);
    let fixed = match name {
        "CAPITAL_FLOW" => Some("separate"),
        _ if d["tdx"].is_string() => d["tdx"].as_str(),
        "SIXPULSE_SIGNAL" | "MSIGM8" | "NINE" | "KDJ_CANDLE" | "ORB5" => Some("main"),
        "SIXPULSE" => Some("separate"),
        _ => None,
    };
    let pane = fixed
        .or_else(|| d["pane"].as_str())
        .or_else(|| d["advanced"].as_str())
        .unwrap_or(match name {
            "EMA" | "SMA" | "BBI" | "BOLL" | "VWAP" | "WMA" | "VWMA" | "DC" => "main",
            _ => "separate",
        });
    let bounds = match name {
        "RSI" | "STOCH" | "DMI" => Some((0, 100)),
        "WR" => Some((-100, 0)),
        "CMF" => Some((-1, 1)),
        _ => None,
    };
    json!({"pane":pane,"locked":fixed.is_some(),"bounds":bounds.map(|(min,max)|json!({"minValue":min,"maxValue":max}))})
}

fn route(d: &Value) -> Value {
    let mut active = Vec::new();
    let mut capital = Vec::new();
    let mut python = Vec::new();
    let mut opening = Vec::new();
    let mut separate = 0;
    let mut resonance = None;
    let mut unavailable = false;
    let mut main_signal = false;
    let mut pane_signal = false;
    let includes = |list: &Value, item: &Value| list.as_array().is_none_or(|v| v.contains(item));
    for (i, row) in items(&d["rows"]).iter().enumerate() {
        let period_ok = if row["fixed"].is_string() {
            row["fixed"] == d["period"]
        } else {
            includes(&row["periods"], &d["period"])
        };
        if row["visible"] != true || !includes(&row["charts"], &d["index"]) || !period_ok {
            continue;
        }
        let name = string(&row["name"]);
        let chief = matches!(name, "CHIEF_RESONANCE" | "CHIEF_RESONANCE_PANE");
        if row["available"] == false {
            unavailable |= chief;
            continue;
        }
        active.push(i);
        separate += usize::from(row["pane"] == "separate");
        if chief {
            resonance.get_or_insert(name);
            main_signal |= name == "CHIEF_RESONANCE";
            pane_signal |= name == "CHIEF_RESONANCE_PANE";
        }
        match name {
            "CAPITAL_FLOW" | "CLASSIFIED_VWAP" => capital.push(i),
            "PYTHON" => python.push(i),
            "ORB5" => opening.push(i),
            _ => {}
        }
    }
    json!({"active":active,"capital":capital,"python":python,"opening":opening,"separateCount":separate,
        "resonanceName":resonance,"resonanceUnavailable":unavailable,"mainSignal":main_signal,"paneSignal":pane_signal,
        "needsRaw":resonance.is_some(),"raw":resonance.is_some()||d["history"]==true||d["adjustment"]=="none"})
}

fn custom(d: &Value) -> Value {
    let title = string(&d["title"]).trim();
    if title.is_empty() {
        return json!({"error":"请填写指标名称"});
    }
    let python = d["language"] == "python";
    let name = if python { "PYTHON" } else { "CUSTOM" };
    if crate::workspace::duplicate(&json!({"rows":d["rows"],"name":name,"title":title})) {
        return json!({"error":"该名称的自定义指标已添加"});
    }
    if python && serde_json::from_str::<Value>(string(&d["inputs"])).is_err() {
        return json!({"error":r#"参数应为 JSON 对象，例如 {"fast":12,"slow":26,"signal":9}"#});
    }
    json!({"name":name,"title":title,"code":string(&d["code"]).trim()})
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "catalog" => catalog(),
        "pins" | "scope" => selection(d),
        "policy" => policy(d),
        "route" => route(d),
        "custom" => custom(d),
        "language" => json!(match (string(&d["next"]), string(&d["code"])) {
            ("python", FORMULA) => PYTHON,
            ("formula", PYTHON) => FORMULA,
            (_, code) => code,
        }),
        "input" => {
            let name = string(&d["name"]).trim();
            let valid = name.len() <= 32
                && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !items(&d["keys"]).iter().any(|s| s == name);
            if valid {
                json!({"name":name,"value":1})
            } else {
                json!({"error":"参数名须以字母开头，且不能重复"})
            }
        }
        _ => Value::Null,
    }
}
