//! Trading plan edits remain local until the user explicitly saves the draft.
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) fn merge(base: &Value, patch: &Value) -> Value {
    let mut out = base.as_object().cloned().unwrap_or_default();
    if let Some(fields) = patch.as_object() {
        out.extend(fields.clone());
    }
    Value::Object(out)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn fill(input: &Value) -> Value {
    let draft = &input["draft"];
    let result = &input["result"];
    let fields = &result["fields"];
    let Some(keys) = input["keys"].as_array().filter(|keys| !keys.is_empty()) else {
        return json!({"notice":"现有内容已保留，暂无可补填的空项。"});
    };
    let mut details = draft["details"].clone();
    let mut levels = merge(&input["defaults"], &details["levels"]);
    let mut patch = json!({"size":draft["size"],"stop":draft["stop"],
        "autofilled":merge(&draft["autofilled"],fields)});
    let agent = result["source"].as_str().is_some_and(|s|s!="local");
    if agent {
        details["author"] = json!("agent");
        patch["fillContext"] = json!({"period":draft["period"],"symbol":input["canonical"],"coverage":result["coverage"]});
    }
    for key in ["title", "entry_note", "exit_note"] {
        if text(&details[key]).is_empty() {
            details[key] = json!(text(&fields[key]));
        }
    }
    if text(&draft["size"]).is_empty() {
        patch["size"] = json!(text(&fields["size"]));
    }
    if levels["take_profit"].is_null() {
        levels["take_profit"] = fields["take_profit"].clone();
    }
    details["levels"] = levels;
    let risk = &mut details["risk"];
    if text(&risk["note"]).is_empty() {
        risk["note"] = json!(text(&fields["risk_note"]));
    }
    if risk["entry_price"].is_null() {
        risk["entry_price"] = fields["entry_price"].clone();
    }
    if risk["defense_reference"].is_null() && draft["stop"].is_null() && !fields["stop"].is_null() {
        patch["stop"] = fields["stop"].clone();
        risk["defense_source"] = json!(fields["defense_source"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("固定价"));
    }
    patch["details"] = details;
    let names = keys
        .iter()
        .filter_map(|k| {
            Some(match text(k) {
                "title" => "名称",
                "entry_note" => "入场条件",
                "exit_note" => "出场条件",
                "risk_note" => "风险说明",
                "entry_price" => "入场参考价",
                "stop" => "防守价",
                "take_profit" => "止盈位",
                "size" => "仓位安排",
                _ => return None,
            })
        })
        .collect::<Vec<_>>()
        .join("、");
    let channels:serde_json::Value=serde_json::from_str(include_str!("../../trading/src/ai_channels.json")).unwrap();
    let source=if agent {channels.as_array().unwrap().iter().find(|c|c["id"]==result["source"])
        .and_then(|c|c["name"].as_str()).unwrap_or("AI 助手")}else{"本地规则"};
    json!({"patch":patch,"notice":format!("{source}已填入{names}。请核对后保存。")})
}

fn context(input: &Value) -> Value {
    let draft = &input["draft"];
    let mut patch = input["next"].clone();
    let generated = &draft["autofilled"];
    let mut details = draft["details"].clone();
    let mut groups = input["groups"].clone();
    let period = patch.get("period").unwrap_or(&draft["period"]);
    for obj in [&mut details, &mut groups] {
        for key in ["entry", "exit"] {
            if let Some(items) = obj[key]["items"].as_array_mut() {
                for item in items {
                    let shift = item["period"] == draft["period"] && item["period"] != *period;
                    if item["source"] == "TREND" && (patch.get("symbol").is_some() || shift) {
                        item["params"] = json!({});
                    }
                    if shift {
                        item["period"] = period.clone();
                    }
                }
            }
        }
    }
    // Clear generated values only while the user has left them unchanged.
    let clear = |v: &Value, k: &str| generated.get(k) == Some(v);
    for k in ["title", "entry_note", "exit_note"] {
        if clear(&details[k], k) {
            details[k] = json!("");
        }
    }
    if clear(&draft["size"], "size") {
        patch["size"] = json!("");
    }
    let risk = &mut details["risk"];
    if clear(&risk["note"], "risk_note") {
        risk["note"] = json!("");
    }
    if clear(&risk["entry_price"], "entry_price") {
        risk["entry_price"] = Value::Null;
    }
    if clear(&draft["stop"], "stop") && risk["defense_reference"].is_null() {
        patch["stop"] = Value::Null;
        risk["defense_source"] = json!("手动填写");
    }
    let mut levels = merge(&input["defaults"], &details["levels"]);
    if clear(&levels["take_profit"], "take_profit") {
        levels["take_profit"] = Value::Null;
    }
    if details["structure_mode"] == "auto" {
        for k in [
            "previous_high",
            "previous_low",
            "platform_high",
            "platform_low",
        ] {
            levels[k] = Value::Null;
        }
    }
    details["levels"] = levels;
    details["mode"] = input["mode"].clone();
    details["references"] = json!([]);
    patch["details"] = details;
    json!({"patch":patch,"groups":groups})
}

fn strategy(input: &Value) -> Value {
    let mut details = input["details"].clone();
    let mut groups = input["groups"].clone();
    let from = details["strategy"].as_str().unwrap_or("indicator");
    if from == "indicator" {
        groups["entry"] = details["entry"].clone();
    }
    if from != "limit_up" {
        groups["exit"] = details["exit"].clone();
    }
    let next = &input["next"];
    details["strategy"] = next.clone();
    if next == "indicator" {
        details["entry"] = groups["entry"].clone();
    } else {
        details["entry"]["items"] = json!([]);
    }
    let mut patch = json!({});
    if next == "limit_up" {
        details["exit"]["items"] = json!([]);
        if !details["risk"]["defense_reference"].is_null() {
            details["risk"]["defense_source"] = json!("固定价");
        }
        details["risk"]["defense_reference"] = Value::Null;
        patch["stop"] = input["stop"].clone();
    } else {
        details["exit"] = groups["exit"].clone();
    }
    patch["details"] = details;
    json!({"groups":groups,"patch":patch})
}

fn history(input: &Value) -> Value {
    let mut rows: Vec<_> = input["items"].as_array().into_iter().flatten().collect();
    let received: HashSet<_> = rows.iter().map(|v| text(&v["id"])).collect();
    rows.extend(
        input["local"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| !received.contains(text(&row["id"]))),
    );
    rows.sort_by(|a, b| text(&b["started"]).cmp(text(&a["started"])));
    rows.truncate(30);
    json!(rows)
}

fn save(input: &Value) -> Value {
    let draft = &input["draft"];
    let details = &draft["details"];
    if !details["risk"]["defense_reference"].is_null() && input["stop"].is_null() {
        return json!({"error":"跟随的防守位暂无行情，请刷新或改为固定价。"});
    }
    if details["structure_mode"] == "auto"
        && input["hasBars"] != true
        && input["priorMode"] == "auto"
    {
        return json!({"error":"计划周期行情未就绪，请刷新后保存，或切换为手动保留原价位。"});
    }
    let join = if details["entry"]["join"] == "all" {
        "，且 "
    } else {
        "，或 "
    };
    let names = input["names"]
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .collect::<Vec<_>>()
        .join(join);
    let mut trigger = [names.as_str(), text(&details["entry_note"])]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if trigger.is_empty() {
        trigger = "待补充入场理由".into();
    }
    let trigger = String::from_utf16_lossy(&trigger.encode_utf16().take(2000).collect::<Vec<_>>());
    let mut body = json!({"symbol":input["canonical"],"period":draft["period"],"side":draft["side"],"status":draft["status"],
        "size":draft["size"],"stop":input["stop"],"trigger":trigger,"details":input["snapshot"],"request_id":input["id"]});
    if let Some(revision) = input.get("revision") {
        body["revision"] = revision.clone();
    }
    json!({"body":body})
}

pub fn dispatch(action: &str, input: &Value) -> Value {
    match action {
        "fill" => fill(input),
        "context" => context(input),
        "strategy" => strategy(input),
        "save" => save(input),
        "fill_history" => history(input),
        "delivery_error" => {
            let row = json!({"id":input["id"],"started":input["started"],"finished":null,"provider":"browser","status":"unknown","error":input["error"]});
            let mut rows = vec![row];
            rows.extend(
                input["local"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(29)
                    .cloned(),
            );
            json!(rows)
        }
        "fill_failure" => {
            let reason = if input["timeout"] == true {
                "等待响应超时，请查看填表记录核对结果"
            } else {
                text(&input["reason"])
            };
            let id = text(&input["id"]);
            if reason.contains(id) {
                json!({"message":reason})
            } else {
                json!({"message":format!("{reason} · 请求编号 {id}"),"delivery":reason})
            }
        }
        _ => crate::plan_editor::dispatch(action, input),
    }
}
