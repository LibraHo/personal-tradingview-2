//! Indicator parameter editor. The host keeps the raw JSON and patches only
//! edited fields so unknown user settings survive a round trip.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
use std::cell::RefCell;

const PERIOD_LIMIT: u16 = 2000;
const AVERAGES: [u16; 3] = [5, 10, 20];
const MACD: [u16; 3] = [12, 26, 9];

fn basic(key: &str) -> Value {
    let (label, fallback, decimal) = match key {
        "fast" => ("快线周期", MACD[0], false),
        "slow" => ("慢线周期", MACD[1], false),
        "signal" => ("信号周期", MACD[2], false),
        "smoothK" => ("K 平滑周期", 3, false),
        "smoothD" => ("D 平滑周期", 3, false),
        "stddev" => ("标准差倍数", 2, true),
        "multiplier" => ("止损倍数", 2, true),
        _ => ("计算周期", 14, false),
    };
    json!({"key":key,"label":label,"fallback":fallback,"min":if decimal{0.01}else{1.0},
        "max":if decimal{100}else{PERIOD_LIMIT},"step":if decimal{0.1}else{1.0}})
}

// Field order is the V1 form, exported JSON and validation order. The same
// schema drives both the editor and computations loaded from a workspace.
fn advanced_schema() -> Value {
    let integer =
        |key: &str, label: &str, value: u16| json!({"key":key,"label":label,"value":value});
    let period = |n| integer("period", "计算周期", n);
    let signal = |n| integer("signal", "信号周期", n);
    let factor = |key: &str, label: &str, value: f64, max: u16| json!({"key":key,"label":label,"value":value,"step":0.01,"max":max});
    let atr = |n| factor("multiplier", "ATR 倍数", n, 100);
    let pair = |fast, slow| {
        vec![
            integer("fast", "快线周期", fast),
            integer("slow", "慢线周期", slow),
        ]
    };
    let mut ppo = pair(12, 26);
    ppo.push(signal(9));
    let mut kdj = vec![
        period(9),
        integer("smoothK", "K 平滑周期", 3),
        integer("smoothD", "D 平滑周期", 3),
    ];
    let candle = kdj.clone();
    kdj.push(json!({"key":"adhesionSpread","label":"粘合最大间距","value":6,"step":0.1,"max":100}));
    kdj.push(integer("adhesionBars", "粘合连续根数", 3));
    let boll = [period(20), factor("stddev", "标准差倍数", 2., 100)];
    let six = [
        ("fast", "MACD 快线", 8),
        ("slow", "MACD 慢线", 13),
        ("signal", "MACD 信号", 5),
        ("kdjPeriod", "KDJ 窗口", 8),
        ("smoothK", "K 平滑", 3),
        ("smoothD", "D 平滑", 3),
        ("rsiFast", "RSI 快线", 5),
        ("rsiSlow", "RSI 慢线", 13),
        ("lwrPeriod", "LWR 窗口", 13),
        ("lwrSmooth1", "LWR 一次平滑", 3),
        ("lwrSmooth2", "LWR 二次平滑", 3),
        ("bbi1", "BBI 周期 1", 3),
        ("bbi2", "BBI 周期 2", 6),
        ("bbi3", "BBI 周期 3", 12),
        ("bbi4", "BBI 周期 4", 24),
        ("mtmFast", "MTM 快线", 5),
        ("mtmFastSmooth", "MTM 快线二次平滑", 3),
        ("mtmSlow", "MTM 慢线", 13),
        ("mtmSlowSmooth", "MTM 慢线二次平滑", 8),
    ]
    .map(|(key, label, n)| integer(key, label, n));
    json!({
        "MSIGM8":[integer("fast","MACD 快线",12),integer("slow","MACD 慢线",26),integer("signal","MACD 信号",9),
            integer("validBars","有效 K 线数",8),{"key":"bufferRate","label":"突破缓冲比例","value":0.0003,"step":0.0001,"min":0,"max":1}],
        "SIXPULSE":six,"SIXPULSE_SIGNAL":six,"KDJ":kdj,"KDJ_CANDLE":candle,"MFI":[period(14)],
        "KC":[period(20),integer("atrPeriod","ATR 周期",10),atr(2.)],"SUPERTREND":[period(10),atr(3.)],
        "SAR":[factor("start","初始加速",0.02,1),factor("increment","加速步长",0.02,1),factor("maximum","最大加速",0.2,1)],
        "STOCHRSI":[integer("rsiPeriod","RSI 周期",14),integer("period","随机窗口",14),
            integer("smoothK","K 平滑周期",3),integer("smoothD","D 平滑周期",3)],
        "HMA":[period(21)],"EXPMA":pair(12,50),"DEMA":[period(20)],"TEMA":[period(20)],
        "TRIX":[period(15),signal(9)],"PPO":ppo,"AO":pair(5,34),"BIAS":[period(6)],
        "CHO":pair(3,10),"BBW":boll,"BBP":boll,"AROON":[period(25)]
    })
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
    let defaults = json!({
       "ORB5":[["lineWidth",2],["lineStyle",2],["extend","day"],["showHigh",true],["showLow",true],["showLabels",true]],
       "EMA":[["periods",AVERAGES]],"SMA":[["periods",AVERAGES]],
       "MACD":[["fast",MACD[0]],["slow",MACD[1]],["signal",MACD[2]]],
       "VWAP":[["reset","session"]],"BBI":[["periods",[3,6,12,24]]],
       "BOLL":[["period",20],["stddev",2]],"ATR":[["period",14],["multiplier",2]],
       "DMI":[["period",14]],"RSI":[["period",14]],"VOLUME":[["period",20]]
    });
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
