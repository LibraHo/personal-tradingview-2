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
