//! Main-chart signal definitions, priority and editable threshold limits.
use serde::Serialize;
use std::cell::RefCell;

#[derive(Serialize)]
struct Mark {
    key: &'static str,
    label: &'static str,
    up: bool,
    color: &'static str,
    mode: &'static str,
}
fn mark(
    key: &'static str,
    label: &'static str,
    up: bool,
    color: &'static str,
    mode: &'static str,
) -> Mark {
    Mark {
        key,
        label,
        up,
        color,
        mode,
    }
}

fn definitions(name: &str) -> Vec<Mark> {
    let mut rows = match name {
        "KDJ" | "KDJ_CANDLE" => {
            let mode = if name == "KDJ_CANDLE" {
                "candle"
            } else {
                "arrow"
            };
            vec![
                mark("低位金叉", "金叉", true, "#ff00ff", mode),
                mark("高位死叉", "死叉", false, "#00ff00", mode),
            ]
        }
        "MACD" => vec![
            mark("golden", "金叉", true, "#ef5350", "arrow"),
            mark("dead", "死叉", false, "#26a69a", "arrow"),
        ],
        "MSIGM8" => {
            return vec![
                mark("buyArrow", "突破", true, "#00d25a", "arrow"),
                mark("sellArrow", "跌破", false, "#ff2d2d", "arrow"),
            ]
        }
        "SIXPULSE" | "SIXPULSE_SIGNAL" => {
            let signal = name == "SIXPULSE_SIGNAL";
            let mode = if signal { "arrow" } else { "off" };
            let mut rows = vec![
                mark("sixRed", "六红", true, "#ef5350", mode),
                mark("sixGreen", "六绿", false, "#26a69a", mode),
                mark("downThree", "降到三红", false, "#43a4db", mode),
                mark("upThree", "升到三红", true, "#eaa440", mode),
            ];
            if signal {
                rows.extend([
                    mark("entry", "上车提示", true, "#ef5350", "arrow"),
                    mark("exit", "下车提示", false, "#26a69a", "arrow"),
                ]);
            }
            return rows;
        }
        _ => return Vec::new(),
    };
    rows.extend([
        mark("bottomDull", "底钝化", true, "#ffd54f", "off"),
        mark("topDull", "顶钝化", false, "#efa84d", "off"),
        mark("bottomFormed", "底部结构", true, "#d882ec", "off"),
        mark("topFormed", "顶部结构", false, "#9367de", "off"),
        mark("bottomDivergence", "底背离", true, "#6baaff", "off"),
        mark("topDivergence", "顶背离", false, "#f39362", "off"),
    ]);
    rows
}

#[derive(Serialize)]
struct Panel {
    rows: Vec<Mark>,
    filters: &'static [[&'static str; 3]],
    clear: &'static [&'static str],
    note: &'static str,
}
fn panel(name: &str) -> Panel {
    let kdj = matches!(name, "KDJ" | "KDJ_CANDLE");
    let pulse = matches!(name, "SIXPULSE" | "SIXPULSE_SIGNAL");
    Panel {
        rows: definitions(name),
        filters: if kdj {
            &[
                ["limitGolden", "goldenBelow", "金叉交点小于"],
                ["limitDead", "deadAbove", "死叉交点大于"],
            ]
        } else {
            &[]
        },
        clear: if kdj {
            &[
                "mainMarkModes",
                "limitGolden",
                "goldenBelow",
                "limitDead",
                "deadAbove",
            ]
        } else {
            &["mainMarkModes"]
        },
        note: if kdj {
            "按 K、D 的交点判断，等于门槛时不标。取消勾选可显示该方向的全部交叉。K、D 同在 25 以下（含）或 75 以上（含）连续三根起标钝化。低位钝化后首次金叉标底部结构，高位钝化后首次死叉标顶部结构，对侧钝化会替换待确认方向。背离比较价格与 K 值的相邻同向峰谷，延后两根确认。"
        } else if pulse {
            "按全部六项计数。进入六红、六绿时标一次。红数从三以上降到三、从三以下升到三时分别标记，连续三红不会重复。"
        } else {
            ""
        },
    }
}
thread_local! {
    static CATALOG:RefCell<Vec<u8>>=RefCell::new({
        let entries=["KDJ","KDJ_CANDLE","MACD","MSIGM8","SIXPULSE","SIXPULSE_SIGNAL"].map(|name|(name,panel(name)));
        serde_json::to_vec(&entries).unwrap()
    });
}
#[no_mangle]
pub extern "C" fn main_mark_catalog() -> *const u8 {
    CATALOG.with_borrow(|data| data.as_ptr())
}
#[no_mangle]
pub extern "C" fn main_mark_catalog_size() -> usize {
    CATALOG.with_borrow(|data| data.len())
}
#[no_mangle]
pub extern "C" fn main_mark_threshold(value: f64, golden: bool) -> f64 {
    if (0.0..=100.0).contains(&value) {
        value
    } else if golden {
        25.0
    } else {
        75.0
    }
}

use crate::plot::color;
use serde_json::{json, Value};
use std::collections::HashMap;

thread_local! {
    static FLAGS:RefCell<Vec<u8>>=RefCell::default();
    static MESSAGE:RefCell<Vec<u8>>=RefCell::default();
}

fn styles(input: &Value) -> Vec<Mark> {
    let mut rows = definitions(input["name"].as_str().unwrap_or_default());
    for row in &mut rows {
        row.mode = match input["modes"][row.key].as_str() {
            Some("candle") => "candle",
            Some("arrow") => "arrow",
            Some("off") => "off",
            _ => row.mode,
        };
    }
    rows
}

fn prepare(input: &Value, rows: &[Mark]) -> Value {
    let enabled = |suffix: &str| {
        rows.iter()
            .any(|r| r.key.ends_with(suffix) && r.mode != "off")
    };
    let mut choices = json!({});
    for row in rows {
        choices[row.key] =
            json!({"mode":row.mode,"color":color(&input["colors"],row.key,row.color)});
    }
    json!({
        "styles":choices,
        "active":enabled(""),
        "structure":input["name"]=="MACD" && (enabled("Formed")||enabled("Dull")),
        "divergence":enabled("Divergence"),
        "closed":input["name"]=="SIXPULSE_SIGNAL" && input["confirm"]!="live",
        "limits":u8::from(input["limitGolden"]!=false) + 2*u8::from(input["limitDead"]!=false)
    })
}

// The bit order belongs to the indicator kernel. The catalog order decides
// which hit may tint a candle; every enabled arrow is emitted independently.
fn project(input: &Value, rows: &[Mark], flags: &[u8]) -> Value {
    let order: &[usize] = match input["name"].as_str() {
        Some("KDJ" | "KDJ_CANDLE") => &[2, 3, 4, 5, 0, 1],
        Some("SIXPULSE" | "SIXPULSE_SIGNAL") => &[0, 1, 2, 3, 4, 5],
        _ => &[0, 1],
    };
    let mut arrows = Vec::new();
    let mut candles = Vec::<(usize, usize)>::new();
    let mut positions = HashMap::new();
    let mut emit = |index: usize, rank: usize| {
        let Some(row) = rows.get(rank) else { return };
        if row.mode == "arrow" {
            arrows.push(json!({"index":index,"key":row.key,"up":row.up,"color":color(&input["colors"],row.key,row.color)}));
        } else if row.mode == "candle" {
            let pos = *positions.entry(index).or_insert_with(|| {
                candles.push((index, rank));
                candles.len() - 1
            });
            candles[pos].1 = candles[pos].1.min(rank);
        }
    };
    for (index, mask) in flags.iter().copied().enumerate() {
        if mask != 0 {
            for (bit, &rank) in order.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    if rank >= rows.len() {
                        // A plain SIXPULSE result cannot contain signal-only votes.
                        return json!({"missingStyle":true});
                    }
                    emit(index, rank);
                }
            }
        }
    }
    if let Some(events) = input["events"].as_array() {
        for event in events {
            let Some(index) = event["index"].as_u64() else {
                continue;
            };
            let state = match event["state"].as_str() {
                Some("dull") => "Dull",
                Some("formed") => "Formed",
                Some("divergence") => "Divergence",
                _ => continue,
            };
            let key = format!("{}{state}", event["side"].as_str().unwrap_or_default());
            if let Some(rank) = rows.iter().position(|row| row.key == key) {
                emit(index as usize, rank);
            }
        }
    }
    let candles = candles
        .into_iter()
        .map(|(index, rank)| {
            let row = &rows[rank];
            (
                index,
                json!({"rank":rank,"key":row.key,"mode":row.mode,"label":row.label,"up":row.up,"color":color(&input["colors"],row.key,row.color)}),
            )
        })
        .collect::<Vec<_>>();
    json!({"arrows":arrows,"candles":candles})
}

// The two layers are independently configurable. Preserve equal-index
// ordering within each layer and compute each wave family at most once.
fn macd_layers(input: &Value) -> Value {
    let params = &input["params"];
    let mut main = Vec::new();
    let mut pane = Vec::new();
    if input["structure"] == true {
        main.push("structure");
    }
    if input["divergence"] == true {
        main.push("divergence");
    }
    if params["nearCross"] != false {
        pane.push("nearCross");
    }
    if params["structureHints"] != false {
        pane.push("structure");
    }
    if params["divergences"] != false {
        pane.push("divergence");
    }
    json!({"main":main, "pane":pane, "labels":params["structureLabels"]!=false,
        "structure":params["structureHints"]!=false})
}

fn adhesion_markers(input: &Value) -> Value {
    let night = usize::from(input["light"] != true);
    let mut markers = Vec::new();
    for span in input["segments"].as_array().into_iter().flatten() {
        let (text, position, palette) = if span["side"] == "high" {
            ("高位粘合", "aboveBar", ["#85540a", "#e7b569"])
        } else {
            ("低位粘合", "belowBar", ["#216599", "#87c1ef"])
        };
        markers.push(json!({"index":span["first"], "last":span["last"], "text":text,
            "marker":{"position":position,"shape":"circle","size":0.5,"color":palette[night],"text":text}}));
    }
    Value::Array(markers)
}

fn pane(input: &Value) -> Value {
    let light = input["light"] == true;
    let mut markers = Vec::new();
    if let Some(events) = input["events"].as_array() {
        for event in events {
            let top = event["side"] == "top";
            let side = if top { "顶" } else { "底" };
            let (text, pair) = match event["state"].as_str() {
                Some("nearCross") => (
                    (if top { "金叉不金" } else { "死叉不死" }).to_string(),
                    ["#466a98", "#a5cfff"],
                ),
                Some("divergence") => (format!("{side}背离"), ["#2555a5", "#96bdff"]),
                Some("dull") => (format!("{side}钝化"), ["#806100", "#f0cb60"]),
                Some("formed") => (format!("{side}结构形成"), ["#9b287d", "#f698dd"]),
                Some("cleared") => (format!("{side}钝化消失"), ["#16705a", "#67d6a2"]),
                _ => continue,
            };
            let mut marker = json!({"position":if top {"aboveBar"} else {"belowBar"},"shape":"circle","size":0.55,"color":pair[usize::from(!light)]});
            if input["labels"] != false {
                marker["text"] = json!(text);
            }
            markers.push(json!({"index":event["index"],"text":text,"marker":marker}));
        }
    }
    markers.sort_by_key(|m| m["index"].as_u64());
    Value::Array(markers)
}

#[no_mangle]
pub extern "C" fn main_mark_flags(len: usize) -> *mut u8 {
    FLAGS.with_borrow_mut(|b| {
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn main_mark_input(len: usize) -> *mut u8 {
    MESSAGE.with_borrow_mut(|b| {
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn main_mark_event() -> usize {
    MESSAGE.with_borrow_mut(|b| {
        let input: Value = serde_json::from_slice(b).unwrap_or(Value::Null);
        let output = match input["action"].as_str() {
            Some("pane") => pane(&input),
            Some("macd_layers") => macd_layers(&input),
            Some("adhesion") => adhesion_markers(&input),
            Some("project") => FLAGS.with_borrow(|flags| project(&input, &styles(&input), flags)),
            _ => prepare(&input, &styles(&input)),
        };
        b.clear();
        serde_json::to_writer(&mut *b, &output).unwrap();
        b.len()
    })
}
#[no_mangle]
pub extern "C" fn main_mark_output() -> *const u8 {
    MESSAGE.with_borrow(|b| b.as_ptr())
}
