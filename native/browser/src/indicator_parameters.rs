//! Indicator parameter editor. The host keeps the raw JSON and patches only
//! edited fields so unknown user settings survive a round trip.
use crate::indicator_schema::{advanced_schema, BBI, FACTOR, LEGACY_PERIOD, MACD, SCAN_PARAMETERS};
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
use std::cell::RefCell;

const PERIOD_LIMIT: u16 = 2000;
const AVERAGES: [u16; 3] = [5, 10, 20];
fn fallback(value: f64, default: u16) -> f64 {
    if value.is_nan() || value == 0.0 {
        f64::from(default)
    } else {
        value
    }
}

// Keep JS numeric conversion at the browser boundary. Non-finite values and
// fractional periods in old workspaces must survive without a JSON round trip.
#[no_mangle]
pub extern "C" fn chart_period(raw: f64) -> f64 {
    fallback(raw, LEGACY_PERIOD).max(1.)
}

#[no_mangle]
pub extern "C" fn chart_factor(raw: f64) -> f64 {
    fallback(raw, FACTOR)
}

#[no_mangle]
pub extern "C" fn chart_macd_period(index: usize, raw: f64) -> f64 {
    fallback(raw, MACD[index])
}

#[no_mangle]
pub extern "C" fn chart_bbi_period(raw: f64) -> f64 {
    // Math.max(1, NaN) is NaN. A bad period leaves the line unpopulated.
    if raw < 1. {
        1.
    } else {
        raw
    }
}

fn basic(key: &str) -> Value {
    let (label, fallback, decimal) = match key {
        "fast" => ("快线周期", MACD[0], false),
        "slow" => ("慢线周期", MACD[1], false),
        "signal" => ("信号周期", MACD[2], false),
        "smoothK" => ("K 平滑周期", 3, false),
        "smoothD" => ("D 平滑周期", 3, false),
        "stddev" => ("标准差倍数", FACTOR, true),
        "multiplier" => ("止损倍数", FACTOR, true),
        _ => ("计算周期", LEGACY_PERIOD, false),
    };
    json!({"key":key,"label":label,"fallback":fallback,"min":if decimal{0.01}else{1.0},
        "max":if decimal{100}else{PERIOD_LIMIT},"step":if decimal{0.1}else{1.0}})
}

thread_local! {static ADVANCED:Value=advanced_schema();}

fn validate_advanced(d: &Value) -> Value {
    if d["empty"] == true {
        return json!({"error":"请输入有效数值"});
    }
    let name = string(&d["name"]);
    ADVANCED.with(|schema| {
        let mut out = json!({});
        for field in items(&schema[name]) {
            let key = string(&field["key"]);
            let input = d["input"].get(key).unwrap_or(&field["value"]);
            let value = input.as_f64().unwrap_or(f64::NAN);
            let max = field["max"].as_u64().unwrap_or(u64::from(PERIOD_LIMIT));
            let fractional = field["step"].is_number();
            let zero = field["min"] == 0;
            // HTML step/min guide editing but do not quantize fractional values.
            if !value.is_finite()
                || value < 0.
                || (!zero && value == 0.)
                || value > max as f64
                || (!fractional && value.fract() != 0.)
            {
                let label = string(&field["label"]);
                let kind = if zero {
                    "非负数"
                } else if fractional {
                    "正数"
                } else {
                    "整数"
                };
                return json!({"error":format!("{label}须为有效{kind}（≤{max}）")});
            }
            out[key] = input.clone();
        }
        let number = |key: &str| out[key].as_f64().unwrap_or(f64::NAN);
        if number("fast") >= number("slow") {
            return json!({"error":"慢线周期须大于快线周期"});
        }
        if matches!(name, "SIXPULSE" | "SIXPULSE_SIGNAL")
            && (number("rsiFast") >= number("rsiSlow") || number("mtmFast") >= number("mtmSlow"))
        {
            return json!({"error":"RSI、MTM 慢线周期须大于快线周期"});
        }
        if name == "SAR"
            && (number("start") > number("maximum") || number("increment") > number("maximum"))
        {
            return json!({"error":"初始加速和步长不得大于最大加速"});
        }
        json!({"values":out})
    })
}

fn signal_settings(d: &Value) -> Value {
    let rows = json!(["MACD", "KDJ", "RSI", "LWR", "BBI", "MTM"]);
    let enabled = items(d.get("enabled").unwrap_or(&rows));
    let n = enabled.len() as u64;
    if n == 0
        || n > 6
        || enabled
            .iter()
            .enumerate()
            .any(|(i, key)| !items(&rows).contains(key) || enabled[..i].contains(key))
    {
        return json!({"error":"请勾选至少一项不重复的六脉指标"});
    }
    let limit = |key: &str, default: u64| {
        d.get(key)
            .map_or(default.min(n), |v| v.as_u64().unwrap_or_default())
    };
    let enter = limit("enterReds", 5);
    let leave = limit("exitGreens", 3);
    if !(1..=n).contains(&enter) || !(1..=n).contains(&leave) {
        return json!({"error":format!("提示门槛须为 1–{n} 的整数")});
    }
    if enter + leave <= n {
        return json!({"error":"上车红数 + 下车绿数须大于参与指标数，避免同根冲突"});
    }
    let confirm = d.get("confirm").map_or("next_bar", string);
    if !matches!(confirm, "next_bar" | "live") {
        return json!({"error":"确认方式不正确"});
    }
    json!({"enabled":enabled,"enter":enter,"leave":leave,"confirm":confirm})
}

const OPENING_WIDTH: u64 = 2;
const OPENING_STYLE: u64 = 2;

fn opening_options(params: &Value) -> Value {
    if !params.is_object() {
        return json!({"error":"开盘高低线参数无效"});
    }
    let integer = |key: &str, fallback| {
        if params[key].is_null() {
            fallback
        } else {
            params[key].as_u64().unwrap_or(u64::MAX)
        }
    };
    let width = integer("lineWidth", OPENING_WIDTH);
    let style = integer("lineStyle", OPENING_STYLE);
    if !(1..=4).contains(&width) || style > 2 {
        return json!({"error":"线宽须为1–4，样式须为0/1/2"});
    }
    let extend = match params.get("extend") {
        None => "day",
        Some(v) if v == "day" || v == "regular" => string(v),
        _ => return json!({"error":"延伸范围无效"}),
    };
    json!({"width":width,"style":style,"extend":extend,"showHigh":params["showHigh"]!=false,
        "showLow":params["showLow"]!=false,"showLabels":params["showLabels"]!=false})
}

fn catalog() -> Value {
    let groups = json!([
     {"name":"MACD","keys":["fast","slow","signal"],"labels":["快线","慢线","信号"]},
     {"name":"KDJ","keys":["kdjPeriod","smoothK","smoothD"],"labels":["窗口","K 平滑","D 平滑"]},
     {"name":"RSI","keys":["rsiFast","rsiSlow"],"labels":["快线","慢线"]},
     {"name":"LWR","keys":["lwrPeriod","lwrSmooth1","lwrSmooth2"],"labels":["窗口","一次平滑","二次平滑"]},
     {"name":"BBI","keys":["bbi1","bbi2","bbi3","bbi4"],"labels":["周期 1","周期 2","周期 3","周期 4"]},
     {"name":"MTM","keys":["mtmFast","mtmFastSmooth","mtmSlow","mtmSlowSmooth"],"labels":["快线","快线平滑","慢线","慢线平滑"]}
    ]);
    // Pairs preserve insertion order in parameter JSON and in the form.
    let mut defaults = json!({
       "ORB5":[["lineWidth",OPENING_WIDTH],["lineStyle",OPENING_STYLE],["extend","day"],["showHigh",true],["showLow",true],["showLabels",true]],
       "EMA":[["periods",AVERAGES]],"SMA":[["periods",AVERAGES]],
       "VWAP":[["reset","session"]],"BBI":[["periods",BBI]]
    });
    for &(name, params) in SCAN_PARAMETERS {
        // The chart has a multi-line moving average and optional ATR stops.
        if !matches!(name, "SMA" | "EMA") {
            defaults[name] = json!(params);
        }
    }
    defaults["ATR"]
        .as_array_mut()
        .unwrap()
        .push(json!(["multiplier", FACTOR]));
    let fields: Value = [
        "period",
        "fast",
        "slow",
        "signal",
        "smoothK",
        "smoothD",
        "multiplier",
        "stddev",
    ]
    .into_iter()
    .map(|k| (k.to_owned(), basic(k)))
    .collect();
    json!({"advancedFields":ADVANCED.with(Clone::clone),"defaults":defaults,"fields":fields,"sixPulseGroups":groups,"lists":["EMA","SMA","BBI"],
 "presets":[AVERAGES,[5,10,20,60],[12,26]],"lineWidths":[1,2,3,4]})
}

fn numeric(d: &Value) -> Value {
    let key = string(&d["key"]);
    let field = basic(key);
    let v = d["value"].as_f64().unwrap_or(f64::NAN);
    // Legacy factor controls advertise max=100 but accept positive typed
    // values up to 2000 on blur, just like the period controls.
    if !v.is_finite()
        || v <= 0.0
        || v > f64::from(PERIOD_LIMIT)
        || (field["step"].as_f64() == Some(1.) && v.fract() != 0.)
    {
        return json!({"error":format!("{}请输入有效正数",string(&field["label"]))});
    }
    if d["name"] == "MACD"
        && match key {
            "fast" => d["slow"].as_f64().is_some_and(|slow| v >= slow),
            "slow" => d["fast"].as_f64().is_some_and(|fast| v <= fast),
            _ => false,
        }
    {
        return json!({"error":"MACD 慢线周期须大于快线周期"});
    }
    json!({"value":v})
}

fn periods(d: &Value) -> Value {
    // The list editor and indicator engine must preserve the same ordering
    // and count duplicates towards the limit before discarding them.
    let plan = crate::indicator_rules::view(&json!({"op":"averages","periods":d["values"]}));
    if plan.get("error").is_some() {
        return json!({"error":"请输入 1–2000 的整数周期，最多 12 条"});
    }
    let values = items(&plan["lines"])
        .iter()
        .map(|pair| &pair[1])
        .collect::<Vec<_>>();
    json!({"value":values,"remove":"period"})
}

fn advanced(d: &Value) -> Value {
    let mut customized = false;
    let fields:Vec<_>=items(&d["fields"]).iter().map(|f|{
  let decimal=f["step"].is_number();
  let v=f["current"].as_f64();
  customized|=v!=f["value"].as_f64();
  json!({"min":f["min"].as_f64().unwrap_or(if decimal{0.001}else{1.0}),
      "max":f["max"].as_f64().unwrap_or(f64::from(PERIOD_LIMIT)),"step":f["step"].as_f64().unwrap_or(1.0)})
 }).collect();
    json!({"fields":fields,"customized":customized,"sixPulse":matches!(string(&d["name"]),"SIXPULSE"|"SIXPULSE_SIGNAL")})
}

fn toggle(d: &Value) -> Value {
    let name = string(&d["name"]);
    let mut enabled: Vec<_> = items(&d["enabled"]).iter().map(string).collect();
    if enabled.contains(&name) {
        enabled.retain(|&v| v != name)
    } else {
        enabled.push(name)
    }
    let count = enabled.len() as u64;
    if count == 0 {
        return json!({"error":"至少保留一项指标"});
    }
    let enter = d["enter"].as_u64().unwrap_or(1).min(count);
    let leave = d["leave"]
        .as_u64()
        .unwrap_or(1)
        .max(count - enter + 1)
        .min(count);
    json!({"value":{"enabled":enabled,"enterReds":enter,"exitGreens":leave}})
}

thread_local! {static BUFFER:RefCell<Vec<u8>>=RefCell::default();}
#[no_mangle]
pub extern "C" fn parameter_input(size: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.resize(size, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn parameter_output() -> *const u8 {
    BUFFER.with_borrow(|b| b.as_ptr())
}
#[no_mangle]
pub extern "C" fn parameter_event() -> usize {
    BUFFER.with_borrow_mut(|b| {
        let d: Value = serde_json::from_slice(b).unwrap_or_default();
        let result = match string(&d["op"]) {
            "catalog" => catalog(),
            "opening" => opening_options(&d["params"]),
            "vwap_column" => match string(&d["reset"]) {
                "never" => Value::Null,
                "day" => json!("trade_date"),
                _ => json!("session_date"),
            },
            "number" => numeric(&d),
            "periods" => periods(&d),
            "advanced" => advanced(&d),
            "validate_advanced" => validate_advanced(&d),
            "signal_settings" => signal_settings(&d),
            "toggle" => toggle(&d),
            _ => Value::Null,
        };
        b.clear();
        serde_json::to_writer(&mut *b, &result).unwrap();
        b.len()
    })
}
