//! Persisted market palettes, preview rules and actions of the candle settings page.
use crate::plot::color;
use serde::Serialize;
use serde_json::{json, Value};
use std::cell::RefCell;

const FIELDS: [(&str, &str); 6] = [
    ("upColor", "上涨实体"),
    ("downColor", "下跌实体"),
    ("wickUpColor", "上涨影线"),
    ("wickDownColor", "下跌影线"),
    ("borderUpColor", "上涨边框"),
    ("borderDownColor", "下跌边框"),
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Palette<'a> {
    up_color: &'a str,
    down_color: &'a str,
    wick_up_color: &'a str,
    wick_down_color: &'a str,
    border_up_color: &'a str,
    border_down_color: &'a str,
}
fn palette(cn: bool) -> Palette<'static> {
    let (up, down) = if cn {
        ("#ed6b7d", "#45caa6")
    } else {
        ("#45caa6", "#ed6b7d")
    };
    Palette {
        up_color: up,
        down_color: down,
        wick_up_color: up,
        wick_down_color: down,
        border_up_color: up,
        border_down_color: down,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Appearance<'a> {
    style: &'static str,
    #[serde(flatten)]
    colors: Palette<'a>,
    show_wicks: bool,
    show_borders: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkedColors<'a> {
    wick_up_color: &'a Value,
    wick_down_color: &'a Value,
    border_up_color: &'a Value,
    border_down_color: &'a Value,
}

fn normalize(raw: &Value, cn: bool) -> Value {
    let mut result = serde_json::to_value(Appearance {
        style: "solid",
        colors: palette(cn),
        show_wicks: true,
        show_borders: false,
    })
    .unwrap();
    for (key, _) in FIELDS {
        if !color(raw, key, "").is_empty() {
            result[key] = raw[key].clone();
        }
    }
    if matches!(
        raw["style"].as_str(),
        Some("solid" | "hollow-up" | "hollow")
    ) {
        result["style"] = raw["style"].clone();
    }
    for key in ["showWicks", "showBorders"] {
        if raw[key].is_boolean() {
            result[key] = raw[key].clone();
        }
    }
    result
}

thread_local! {
    static INPUT:RefCell<Vec<u8>>=RefCell::default();
    static OUTPUT:RefCell<Vec<u8>>=RefCell::default();
}
#[no_mangle]
pub extern "C" fn candle_settings_input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|b| {
        b.resize(len, 0);
        b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn candle_settings_output() -> *const u8 {
    OUTPUT.with_borrow(|b| b.as_ptr())
}

#[no_mangle]
pub extern "C" fn candle_settings_event() -> usize {
    let input: Value = INPUT.with_borrow(|b| serde_json::from_slice(b).unwrap_or(Value::Null));
    let cn = input["market"] == "CN";
    let name = if cn { "A 股" } else { "美股" };
    let appearance = &input["appearance"];
    let style = &appearance["style"];
    let up = &appearance["upColor"];
    let down = &appearance["downColor"];
    let borders = style != "solid" || appearance["showBorders"] == true;
    let fill = [
        if style == "hollow" || style == "hollow-up" {
            json!("transparent")
        } else {
            up.clone()
        },
        if style == "hollow" {
            json!("transparent")
        } else {
            down.clone()
        },
    ];
    OUTPUT.with_borrow_mut(|b| {
      b.clear();
      match input["action"].as_str() {
        Some("normalize") => serde_json::to_writer(&mut *b,&normalize(appearance,cn)),
        Some("series") => {
            let mut options = json!({"borderVisible":borders,"wickVisible":appearance["showWicks"]});
            for (key,_) in FIELDS { options[key]=appearance[key].clone(); }
            serde_json::to_writer(&mut *b,&json!({"options":options,"fill":fill}))
        }
        Some("default" | "restore") => serde_json::to_writer(&mut *b, &Appearance {
            style:"solid", colors:palette(cn), show_wicks:true, show_borders:false
        }),
        Some("palette-us" | "palette-cn") => serde_json::to_writer(&mut *b, &palette(input["action"]=="palette-cn")),
        Some("match") => serde_json::to_writer(&mut *b, &LinkedColors {
            wick_up_color:up,wick_down_color:down,border_up_color:up,border_down_color:down
        }),
        Some("shell")=>serde_json::to_writer(&mut *b,&json!({"html":include_str!("candle_settings.html"),"colors":FIELDS})),
        Some("view")=>serde_json::to_writer(&mut *b,&json!({"editing":format!("正在设置：{name}"),"restore":format!("恢复{name}默认样式与配色"),
            "forced":style!="solid","borderNote":if style!="solid" {"（空心样式必需）"} else {""},
            "borders":borders, "wicks":appearance["showWicks"],
            "fill":fill})),
        _=>serde_json::to_writer(&mut *b,&Value::Null)
      }.unwrap();
      b.len()
    })
}
