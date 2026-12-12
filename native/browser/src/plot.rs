//! Plot metadata crosses the boundary once per series. Samples use numeric
//! roles so the chart does not serialize whole OHLC histories as JSON.
use serde_json::{json, Value};

pub fn color<'a>(colors: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    colors[key]
        .as_str()
        .filter(|s| {
            s.len() == 7
                && s.starts_with('#')
                && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        })
        .unwrap_or(fallback)
}

fn default_color(name: &str, label: &str, index: usize) -> &'static str {
    match name {
        "VORTEX" => return if label == "VI+" { "#26a69a" } else { "#ef5350" },
        "CAPITAL_FLOW" | "CLASSIFIED_VWAP" => {
            return match label {
                "整体" | "全部" => "#d3dce9",
                "主力" | "大单" => "#ffc86d",
                "特大单" => "#f58291",
                "中单" => "#9e89fa",
                "小单" => "#65d6bb",
                _ => "#74a9ff",
            }
        }
        "KDJ_CANDLE" => match label {
            "低位金叉" => return "#ff00ff",
            "高位死叉" => return "#00ff00",
            "连续极值" => return "#ffff00",
            _ => (),
        },
        "NINE" => {
            return if label == "上涨计数" {
                "#26a69a"
            } else {
                "#ef5350"
            }
        }
        "ORB5" => {
            return if label == "high" {
                "#ffc86d"
            } else {
                "#74a9ff"
            }
        }
        _ => (),
    }
    let palette = [
        "#74a9ff", "#ffc86d", "#9e89fa", "#65d6bb", "#f58291", "#d3dce9",
    ];
    let base = match name {
        "SMA" | "RSI" => 1,
        "VWAP" => 2,
        "BBI" | "DMI" | "VOLUME" => 3,
        "BOLL" => 4,
        "ATR" => 5,
        _ => 0,
    };
    let line = match label.to_ascii_lowercase().as_str() {
        "main" | "macd" | "mid" | "plus_di" | "volume" => 0,
        "signal" | "upper" | "minus_di" | "average" => 1,
        "hist" | "lower" | "adx" => 2,
        _ => index,
    };
    palette[(base + line % palette.len()) % palette.len()]
}

fn title(input: &Value, name: &str, label: &str) -> String {
    if input["separate"] == true {
        return String::new();
    }
    let custom = input["title"].as_str().filter(|s| !s.is_empty());
    if matches!(name, "CAPITAL_FLOW" | "CLASSIFIED_VWAP") {
        let name = if name == "CAPITAL_FLOW" {
            "资金流"
        } else {
            "分类 VWAP"
        };
        return format!("{name} {label}");
    }
    if input["structure"] == true {
        let label = match label {
            "macd" => "DIF",
            "signal" => "DEA",
            "hist" => "MACD",
            _ => label,
        };
        return format!("{} {label}", custom.unwrap_or("定量结构"));
    }
    if let Some(custom) = custom {
        return format!("{custom} {label}");
    }
    if label
        .strip_prefix("EMA")
        .or_else(|| label.strip_prefix("MA"))
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_digit()))
    {
        return label.to_owned();
    }
    if label == "main" && matches!(name, "EMA" | "SMA" | "WMA" | "VWMA") {
        let period = input["params"]
            .as_str()
            .and_then(|p| serde_json::from_str::<Value>(p).ok())
            .and_then(|params| match &params["period"] {
                Value::String(s) if !s.is_empty() => Some(s.clone()),
                Value::Number(n) if n.as_f64() != Some(0.) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| {
                if matches!(name, "WMA" | "VWMA") {
                    "20".into()
                } else {
                    "14".into()
                }
            });
        return format!("{}{period}", if name == "SMA" { "MA" } else { name });
    }
    format!("{name} {label}")
}

const PLAIN: u32 = 0;
const MACD: u32 = 1;
const TREND: u32 = 2;
const OSCILLATOR: u32 = 3;
const VOLUME: u32 = 4;
const CAPITAL: u32 = 5;

fn hidden(name: &str, label: &str) -> bool {
    (name == "ATR" && label.starts_with("stop_")) || (name == "SUPERTREND" && label == "direction")
}

// Readouts retain the declared line order. Only drawing order changes, so
// the MACD histogram paints behind DIF and DEA without changing their colors.
fn series_plan(name: &str, input: &Value) -> Value {
    let keys = input["keys"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut order = (0..keys.len()).collect::<Vec<_>>();
    if name == "MACD" {
        order.sort_by_key(|&i| keys[i] != "hist");
    }
    let mut columns = Vec::new();
    let mut add = |key: &str, meta: &Value| {
        if hidden(name, key) {
            return;
        }
        let label = match (name, key) {
            ("MACD", "macd") => "DIF",
            ("MACD", "signal") => "DEA",
            ("MACD", "hist") => "柱",
            (_, "main") => "数值",
            (_, "SCORE") => "红灯数",
            _ => meta["label"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(key),
        };
        let fallback = meta["color"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_color(name, key, columns.len()));
        let color = color(&input["colors"], key, fallback);
        columns.push(
            json!({"key":key,"label":label,"color":color,"histogram":name=="MACD" && key=="hist"}),
        );
    };
    if let Some(plots) = input["plots"].as_array() {
        for plot in plots {
            if let Some(key) = plot[0].as_str() {
                add(key, &plot[1]);
            }
        }
    } else if name == "SIXPULSE" {
        for key in ["SCORE", "MACD", "KDJ", "RSI", "LWR", "BBI", "MTM"] {
            add(key, &Value::Null);
        }
    } else {
        for key in keys.iter().filter_map(Value::as_str) {
            add(key, &Value::Null);
        }
    }
    json!({"order":order,"columns":columns})
}

pub fn settings(input: &Value) -> Value {
    let name = input["name"].as_str().unwrap_or_default();
    if input["action"] == "series" {
        return series_plan(name, input);
    }
    let label = input["label"].as_str().unwrap_or_default();
    let index = input["index"].as_u64().unwrap_or_default() as usize;
    let default = default_color(name, label, index);
    if input["action"] == "default" {
        return Value::from(default);
    }
    let colors = &input["colors"];
    let appearance = &input["appearance"];
    let (mode, palette) = match (name, label) {
        ("MACD" | "PPO", "hist") => (
            MACD,
            vec![
                color(colors, "positiveStrong", "#26A69A"),
                color(colors, "positiveWeak", "#B2DFDB"),
                color(colors, "negativeStrong", "#FF5252"),
                color(colors, "negativeWeak", "#FFCDD2"),
            ],
        ),
        ("SUPERTREND", _) => (
            TREND,
            vec![
                color(colors, "up", "#26a69a"),
                color(colors, "down", "#ef5350"),
            ],
        ),
        ("AO", _) => (
            OSCILLATOR,
            vec![
                color(colors, "rising", "#26a69a"),
                color(colors, "falling", "#ef5350"),
            ],
        ),
        ("VOLUME", "volume") => (
            VOLUME,
            vec![
                color(colors, "volumeUp", color(appearance, "upColor", "#45caa6")),
                color(
                    colors,
                    "volumeDown",
                    color(appearance, "downColor", "#ed6b7d"),
                ),
            ],
        ),
        ("CAPITAL_FLOW" | "CLASSIFIED_VWAP", _) => (CAPITAL, vec![]),
        _ => (PLAIN, vec![]),
    };
    let price = if matches!(
        name,
        "CAPITAL_FLOW" | "VOLUME" | "OBV" | "ADL" | "PVT" | "CHO"
    ) {
        json!({"type":"volume"})
    } else {
        json!({"type":"price","precision":3,"minMove":0.001})
    };
    let mut options = json!({"color":color(colors,label,default),"lineWidth":2,"priceFormat":price,
        "lastValueVisible":index==0,"priceLineVisible":false,"title":title(input,name,label)});
    if name == "SAR" {
        options["lineVisible"] = false.into();
        options["pointMarkersVisible"] = true.into();
        options["pointMarkersRadius"] = 2.into();
    }
    json!({"hidden":hidden(name,label),
        "histogram":matches!(label,"hist"|"volume"),"volume":mode==VOLUME,"mode":mode,"palette":palette,"options":options})
}

#[no_mangle]
pub extern "C" fn candle_side(open: f64, close: f64) -> usize {
    usize::from(!(close >= open))
}

// 0 omit, 1 reserve a time slot, 2 inherit series color, 3+ palette index.
#[no_mangle]
pub extern "C" fn plot_role(
    mode: u32,
    value: f64,
    prior: f64,
    direction: f64,
    open: f64,
    close: f64,
) -> usize {
    if !value.is_finite() {
        return usize::from(mode == CAPITAL);
    }
    3 + match mode {
        MACD if value >= 0. => usize::from(prior.is_finite() && prior >= 0. && value < prior),
        MACD => 2 + usize::from(prior.is_finite() && prior < 0. && value > prior),
        TREND => usize::from(direction != 1.),
        OSCILLATOR => usize::from(!(value >= prior)),
        VOLUME => candle_side(open, close),
        _ => return 2,
    }
}

thread_local! {static BUFFER:std::cell::RefCell<Vec<u8>>=std::cell::RefCell::default();}
#[no_mangle]
pub extern "C" fn plot_input(size: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.resize(size, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn plot_settings() -> usize {
    BUFFER.with_borrow_mut(|b| {
        let input = serde_json::from_slice(b).unwrap_or(Value::Null);
        b.clear();
        serde_json::to_writer(&mut *b, &settings(&input)).unwrap();
        b.len()
    })
}
#[no_mangle]
pub extern "C" fn plot_output() -> *const u8 {
    BUFFER.with_borrow(|b| b.as_ptr())
}
