//! Scanner history and delivery receipt markup. Dates are localized by the browser.
use crate::{
    limit_board::escape,
    scan_history::{text, truth},
};
use serde_json::Value;
use std::fmt::Write;

fn label(value: &Value) -> String {
    escape(&text(value))
}
fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn disabled(value: bool) -> &'static str {
    if value {
        " disabled"
    } else {
        ""
    }
}

fn buttons(out: &mut String, actions: &Value, busy: bool) {
    for pair in rows(actions) {
        let _ = write!(
            out,
            r#"<button data-action="{}"{}>{}</button>"#,
            label(&pair[0]),
            disabled(busy),
            label(&pair[1])
        );
    }
}

pub fn controls(data: &Value) -> String {
    let mut out = String::new();
    buttons(&mut out, &data["actions"], truth(&data["busy"]));
    out
}

pub fn history(data: &Value) -> String {
    let jobs = rows(&data["rows"]);
    let busy = truth(&data["busy"]);
    let mut out = format!(
        "<h3>扫描记录 <small>北京时间 · 本页 {} 次</small></h3>",
        jobs.len()
    );
    if jobs.is_empty() {
        out.push_str("<p>还没有扫描任务。提交后会在这里记录时间、进度和参数。</p>");
    } else {
        out.push_str(r#"<div class="scan-job-history-table"><table class="market-table"><thead><tr><th>方案 / 任务</th><th>触发来源 / 范围 / 条件</th><th>状态 / 进度</th><th>创建 / 开始</th><th>完成时间</th><th>操作</th></tr></thead><tbody>"#);
        for (i, job) in jobs.iter().enumerate() {
            let field = |key: &str| label(&job[key]);
            let selected = if job["id"] == data["selectedId"] && data.get("selectedId").is_some() {
                "selected"
            } else {
                ""
            };
            let _ = write!(
                out,
                r#"<tr class="{selected}" data-index="{i}"><td><button class="scan-job-link" data-action="select"{}>{}</button><small>{}</small><small class="scan-job-id">{}</small></td><td><strong>{}</strong><small>{}</small><small>{}</small>"#,
                disabled(busy),
                field("name"),
                field("market"),
                field("id"),
                field("source"),
                field("scope"),
                field("conditions")
            );
            if truth(&job["missing"]) {
                out.push_str("<small>有指定分组缺失</small>");
            }
            let _ = write!(
                out,
                "</td><td><strong>{}</strong><small>{}</small><small>{}</small>",
                field("status"),
                field("progress"),
                field("error")
            );
            if !job["push"].is_null() {
                let _ = write!(out, "<small>{}</small>", field("push"));
            }
            let _ = write!(
                out,
                r#"<small>{}</small></td><td>{}<small>开始 {}</small></td><td>{}</td><td><div class="scan-job-actions" role="group" aria-label="任务操作">"#,
                field("current"),
                field("created"),
                field("started"),
                field("finished")
            );
            buttons(&mut out, &job["controls"], busy);
            out.push_str("</div></td></tr>");
        }
        out.push_str("</tbody></table></div>");
    }
    let older = truth(&data["isOlder"]);
    let more = truth(&data["hasMore"]);
    if older || more {
        let _ = write!(
            out,
            r#"<div class="scan-job-actions"><button data-action="latest"{}>最新记录</button><button data-action="older"{}>更早记录</button></div>"#,
            disabled(busy || !older),
            disabled(busy || !more)
        );
    }
    out
}

pub fn receipts(data: &Value) -> String {
    let mut out = String::from("<h4>本次推送记录</h4>");
    if truth(&data["message"]) {
        let _ = write!(out, "<p>{}</p>", label(&data["message"]));
    }
    for signal in rows(&data["signals"]) {
        let _ = write!(
            out,
            "<div><strong>{}</strong><small> · {}</small>",
            label(&signal["header"]),
            label(&signal["detected"])
        );
        if truth(&signal["reason"]) {
            let _ = write!(out, "<p>{}</p>", label(&signal["reason"]));
        }
        for d in rows(&signal["deliveries"]) {
            let _ = write!(
                out,
                "<p>{}{} {}</p>",
                label(&d["prefix"]),
                label(&d["updated"]),
                label(&d["error"])
            );
        }
        out.push_str("</div>");
    }
    if !rows(&data["reasons"]).is_empty() {
        out.push_str("<ul>");
        for reason in rows(&data["reasons"]) {
            let _ = write!(out, "<li>{}</li>", label(reason));
        }
        out.push_str("</ul>");
    }
    out
}
