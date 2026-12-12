//! How the monitor list distinguishes a scheduled task from its current and last completed runs.
use crate::monitor_timing::state;
use crate::scan_history::{text, truth};
use serde_json::{json, Value};

pub(super) fn notice(m: &Value) -> String {
    let queued = &m["start_notice_channels"];
    if queued.as_f64().unwrap_or(0.) > 0. {
        return format!("开始通知已加入推送队列（{} 个渠道）。", text(queued));
    }
    if m["push_channel_ids"].as_array().is_none_or(Vec::is_empty) && !truth(&m["push_channels"]) {
        return "仅记录信号。".into();
    }
    if queued.as_f64() == Some(0.) {
        "开始通知未入队。".into()
    } else {
        String::new()
    }
}
pub(super) fn monitor_state(m: &Value, market: &str, clocks: &Value) -> Value {
    match m["validity_status"].as_str() {
        Some("triggered") => return json!(["已触发失效", "ended"]),
        Some("expired") => return json!(["已到期", "ended"]),
        _ => {}
    }
    let job = &m["active_job"];
    let work = match job["status"].as_str() {
        Some("running") => Some(("检查中", "active")),
        Some("queued") => Some(("排队中", "waiting")),
        Some("pausing") => Some(("正在暂停检查", "active")),
        Some("paused") => Some(("本次检查已暂停", "paused")),
        Some("cancelling") => Some(("正在取消检查", "active")),
        _ => None,
    };
    let enabled = truth(&m["enabled"]);
    if let Some((label, kind)) = work {
        let mut details = vec![];
        if truth(&job["total"]) && !job["done"].is_null() {
            details.push(format!(
                "已检查 {}/{} 项",
                text(&job["done"]),
                text(&job["total"])
            ));
        }
        if !enabled {
            details.push("后续调度已暂停".into());
        }
        return json!([
            label,
            kind,
            (!details.is_empty()).then(|| details.join(" · "))
        ]);
    }
    if !enabled {
        return json!(["已暂停", "paused"]);
    }
    let label = match m["schedule_state"].as_str() {
        Some("outside_session") => "时段外等待",
        Some("market_closed") => "休市等待",
        Some("calendar_pending") => "等待确认交易日",
        Some("waiting") => "等待检查",
        _ => match state(m, true, market, clocks) {
            "已启用" => "等待检查",
            other => other,
        },
    };
    json!([label, "waiting"])
}
fn fallback<'a>(value: &'a Value, other: &'a Value) -> &'a Value {
    if value.is_null() {
        other
    } else {
        value
    }
}
pub(super) fn last_result(m: &Value) -> Value {
    let job = &m["last_completed_job"];
    let status = fallback(&job["status"], &m["last_status"]);
    let last = &m["last_job"];
    let previous = if truth(last) && last != &m["active_job"]["id"] {
        last
    } else {
        &Value::Null
    };
    let id = fallback(&job["id"], previous);
    let time = fallback(&job["finished"], &m["last_run"]);
    let count = &job["matched_count"];
    let hits = || format!(" · 命中 {} 项", text(count));
    let (label, tone) = match status.as_str() {
        Some("completed") => {
            let matches = if count.is_null() {
                String::new()
            } else if count.as_f64().unwrap_or(0.) > 0. {
                hits()
            } else {
                " · 无命中".into()
            };
            (format!("已完成{matches}"), "success")
        }
        Some("partial") => {
            let mut label = "部分完成".to_owned();
            if truth(count) {
                label.push_str(&hits());
            }
            if truth(&job["failure_count"]) {
                label.push_str(&format!(" · {} 项异常", text(&job["failure_count"])));
            }
            (label, "warning")
        }
        Some("failed") => (
            (if !truth(time) && !truth(job) {
                "调度失败"
            } else {
                "检查失败"
            })
            .into(),
            "error",
        ),
        Some("cancelled") => ("已取消".into(), "neutral"),
        Some("interrupted") => ("已中断".into(), "warning"),
        _ => return json!(["尚无检查结果", "neutral"]),
    };
    json!([label, tone, time, id])
}
