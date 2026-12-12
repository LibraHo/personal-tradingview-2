//! Keep template names and parameter strings in the browser. Only return
//! indices and the trimmed UTF-16 span so legacy names round-trip unchanged.
use crate::{
    js_text::js_space,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "read" => {
            if d["valid"] != true {
                return json!({"error":"模板数据无效"});
            }
            let accepted = items(&d["lists"])
                .iter()
                .enumerate()
                .filter_map(|(i, list)| (list == true).then_some(i))
                .collect::<Vec<_>>();
            json!({"accepted":accepted})
        }
        "save" => {
            if d["ready"] != true || d["saving"] == true {
                return Value::Null;
            }
            let name = items(&d["name"]);
            let space = |v: &Value| v.as_u64().is_some_and(|u| js_space(u as u16));
            let Some(first) = name.iter().position(|v| !space(v)) else {
                return Value::Null;
            };
            let end = name.iter().rposition(|v| !space(v)).unwrap() + 1;
            json!([first, end])
        }
        "ack" => {
            if d["ok"] == true && d["saved"] == true {
                return json!({"commit":true});
            }
            let detail = string(&d["detail"]);
            let error = if !detail.is_empty() {
                detail
            } else if d["status"] == 413 {
                "设置过大"
            } else {
                "模板保存失败，请重试"
            };
            json!({"commit":false,"error":error})
        }
        _ => Value::Null,
    }
}
