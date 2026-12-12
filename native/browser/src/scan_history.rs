//! Browser projection of scanner job history, permitted controls and per-run delivery receipts.
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {static BUFFER:RefCell<Buffer>=RefCell::default();}

pub(super) fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}
pub(super) fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.),
        _ => true,
    }
}
fn or(v: &Value, other: &str) -> String {
    if truth(v) {
        text(v)
    } else {
        other.to_owned()
    }
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

pub(super) fn status(code: &str) -> &str {
    match code {
        "queued" => "排队中",
        "running" => "扫描中",
        "pausing" => "正在暂停",
        "paused" => "已暂停",
        "cancelling" => "正在取消",
        "cancelled" => "已取消",
        "completed" => "扫描完成",
        "partial" => "部分完成",
        "failed" => "执行失败",
        "interrupted" => "服务中断",
        other => other,
    }
}
fn phase(code: &str) -> Option<&str> {
    Some(match code {
        "queued" => "等待执行",
        "resolving_scope" => "正在确认扫描名单",
        "loading" => "读取行情",
        "evaluating" => "计算条件",
        "paused" => "已暂停",
        "cancelled" => "已取消",
        "finished" => "已结束",
        "failed" => "执行失败",
        _ => return None,
    })
}
pub(super) fn source(job: &Value) -> &'static str {
    if job["source"] == "monitor" || truth(&job["monitor_id"]) {
        "NAS 定时监控"
    } else {
        match job["source"].as_str() {
            Some("browser") => "页面人工提交",
            Some("api") => "API 提交",
            _ => "历史来源未记录",
        }
    }
}
fn controls(code: &str) -> Vec<(&str, &str)> {
    let mut buttons = vec![];
    if matches!(code, "queued" | "running") {
        buttons.push(("pause", "暂停任务"))
    }
    if matches!(code, "paused" | "interrupted") {
        buttons.push(("resume", "继续任务"))
    }
    if matches!(code, "queued" | "running" | "pausing" | "paused") {
        buttons.push(("cancel", "取消任务"))
    }
    buttons
}
fn delivery(status: &str, detail: bool) -> &str {
    match (status, detail) {
        ("pending", true) => "已触发，排队待发",
        ("pending", false) => "排队待发",
        ("sending", _) => "发送中",
        ("accepted", _) => "接收端已确认",
        ("retry", true) => "发送失败，等待重试",
        ("retry", false) => "等待重试",
        ("failed", _) => "发送失败",
        ("unknown", true) => "发送结果未确认",
        ("unknown", false) => "结果未确认",
        ("cancelled", true) => "订阅已变更，投递已取消",
        ("cancelled", false) => "投递已取消",
        ("skipped", false) => "未推送",
        _ => status,
    }
}
fn push_summary(job: &Value) -> String {
    if !truth(&job["push_counts"]) {
        return "推送记录未知".into();
    }
    let counts = items(&job["push_counts"])
        .iter()
        .map(|e| {
            format!(
                "{} {}",
                delivery(e[0].as_str().unwrap_or(""), false),
                text(&e[1])
            )
        })
        .collect::<Vec<_>>();
    if counts.is_empty() {
        if truth(&job["complete"]) {
            "未触发推送"
        } else {
            "尚未触发推送"
        }
        .into()
    } else {
        counts.join(" · ")
    }
}
fn history(job: &Value) -> Value {
    let code = job["status"].as_str().unwrap_or("");
    let market = match job["market"].as_str() {
        Some("CN") => "A 股",
        Some("US") => "美股",
        _ => "跨市场",
    };
    let live = if truth(&job["live"]) {
        "含未收线"
    } else {
        "仅收线"
    };
    let groups = items(&job["scope_summary"]["selected_groups"])
        .iter()
        .map(text)
        .collect::<Vec<_>>()
        .join("、");
    let mut progress = if truth(&job["total"]) {
        format!(
            "{} / {}",
            job.get("done")
                .map(text)
                .unwrap_or_else(|| "undefined".into()),
            text(&job["total"])
        )
    } else if code == "cancelled" {
        "未开始".into()
    } else {
        "名单待确认".into()
    };
    if truth(&job["queue_position"]) {
        progress.push_str(&format!(" · 排队第 {} 位", text(&job["queue_position"])))
    }
    let mut error = text(&job["error"]);
    if error.is_empty() && truth(&job["failure_count"]) {
        error = format!(
            "{} 项扫描失败，点击方案查看原因",
            text(&job["failure_count"])
        )
    }
    let conditions = if job["condition_count"].is_null() {
        "—".into()
    } else {
        text(&job["condition_count"])
    };
    json!({
        "id":job["id"],"name":or(&job["plan_name"],"扫描任务"),
        "market":format!("{market} · {live} · v{}",or(&job["plan_version"],"1")),
        "source":source(job),"scope":if groups.is_empty(){"分组详情见任务记录"}else{&groups},
        "conditions":format!("{conditions} 条条件 · 点击方案查看完整参数"),
        "missing":!items(&job["scope_summary"]["missing_groups"]).is_empty(),
        "status":status(code),"progress":progress,"error":error,
        "push":if truth(&job["monitor_id"]){Some(push_summary(job))}else{None},
        "current":format!("{} {}",text(&job["current_symbol"]),text(&job["current_period"])),
        "created":job["created"],"started":job["started"],"finished":job["finished"],"controls":controls(code)
    })
}
fn audit(job: &Value) -> Value {
    let audit = &job["push_audit"];
    if !truth(&audit["known"]) {
        return json!({"message":"这次扫描未保存推送关联记录，无法核实是否发出。","signals":[],"reasons":[]});
    }
    let signals = items(&audit["signals"]);
    if !signals.is_empty() {
        let rows=signals.iter().map(|signal|{
            let receipts=items(&signal["deliveries"]).iter().map(|d|json!({"id":d["channel_id"],"prefix":format!("{} · {} · 尝试 {} 次 · ",text(&d["channel"]),delivery(d["status"].as_str().unwrap_or(""),true),text(&d["attempts"])),"updated":d["updated"],"error":text(&d["error"])})).collect::<Vec<_>>();
            json!({"id":signal["event_id"],"header":format!("{} · {} · {}",text(&signal["symbol"]),text(&signal["period"]),if signal["confirmation"]=="confirmed"{"收盘确认"}else{"盘中预览"}),"detected":signal["detected_at"],
                "reason":if truth(&signal["reason"]){format!("未推送 · {}",text(&signal["reason"]))}else{String::new()},"deliveries":receipts})
        }).collect::<Vec<_>>();
        return json!({"message":"","reasons":[],"signals":rows});
    }
    let mut order = Vec::new();
    let mut counts = HashMap::new();
    for row in items(&job["results"]) {
        let reason = if row["status"] == "failed" {
            "行情或条件计算失败".into()
        } else {
            or(&row["signal_note"], &text(&row["note"]))
        };
        if !reason.is_empty() {
            if !counts.contains_key(&reason) {
                order.push(reason.clone());
            }
            *counts.entry(reason).or_insert(0usize) += 1;
        }
    }
    let reasons = order
        .iter()
        .map(|r| format!("{r}（{} 项）", counts[r]))
        .collect::<Vec<_>>();
    let active = matches!(
        job["status"].as_str(),
        Some("queued" | "running" | "pausing" | "paused" | "cancelling")
    );
    let mut message = if active {
        "本次尚未触发推送"
    } else {
        "本次未触发推送"
    }
    .to_owned();
    if reasons.is_empty() {
        message.push_str(" · ");
        message.push_str(&or(
            &job["error"],
            if active {
                "等待检查结果"
            } else if job["status"] == "completed" {
                "本次没有产生新信号"
            } else {
                "扫描未完整执行"
            },
        ))
    }
    json!({"message":message,"reasons":reasons,"signals":[]})
}

#[no_mangle]
pub extern "C" fn scan_history_input(len: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|b| {
        b.input.resize(len, 0);
        b.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn scan_history_view(kind: u32) -> *const u8 {
    BUFFER.with_borrow_mut(|b| {
        let data: Value = serde_json::from_slice(&b.input).unwrap_or(Value::Null);
        let value = match kind {
            0 => Value::Array(items(&data).iter().map(history).collect()),
            1 => audit(&data),
            2 => json!(controls(data.as_str().unwrap_or(""))),
            3 => json!(status(data.as_str().unwrap_or(""))),
            4 => json!(phase(data.as_str().unwrap_or(""))),
            6 => Value::String(crate::scan_history_html::history(&data)),
            7 => Value::String(crate::scan_history_html::controls(&data)),
            8 => Value::String(crate::scan_history_html::receipts(&data)),
            9 => Value::String(crate::scan_audit::render(&data)),
            10 => Value::String(crate::scan_rules::summary(&data)),
            11 => Value::String(crate::scan_rules::hint(&data)),
            12 => Value::String(crate::scan_rules::check(&data)),
            13 => Value::String(crate::scan_rules::period(data.as_str().unwrap_or_default())),
            14 => json!(crate::scan_rules::line(data.as_str().unwrap_or_default())),
            _ => json!(source(&data)),
        };
        b.output.clear();
        serde_json::to_writer(&mut b.output, &value).unwrap();
        b.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn scan_history_size() -> usize {
    BUFFER.with_borrow(|b| b.output.len())
}
