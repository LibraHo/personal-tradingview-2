//! Presentation and request policy for daily/weekly journals and the history tab.
use crate::{
    analytics_view::text,
    scan_panel::{items, query_field, string},
};
use chrono::{Datelike, Months, NaiveDate, TimeDelta};
use serde_json::{json, Value};
use std::fmt::Write;

fn day(d: &Value) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(string(&d["day"]), "%Y-%m-%d").ok()
}

fn history(d: &Value) -> Value {
    let Some(first) = day(d).and_then(|v| v.with_day(1)) else {
        return Value::Null;
    };
    let Some(prev) = first.pred_opt() else {
        return Value::Null;
    };
    let Some(next) = first.checked_add_months(Months::new(1)) else {
        return Value::Null;
    };
    let mut html = format!(
        r#"<div class="review-section-heading"><div><span class="review-eyebrow">PAST ENTRIES</span><h2>{} 的复盘记录</h2></div><div class="review-month-nav"><button aria-label="上个月" data-month="{prev}">上个月</button><button aria-label="下个月" data-month="{next}">下个月</button></div></div>"#,
        first.format("%Y-%m")
    );
    let rows = items(&d["history"]);
    if rows.is_empty() {
        write!(html,r#"<div class="review-empty">这个月还没有保存的复盘。<button data-day="{}">记录选中日期</button></div>"#,text(&d["day"])).unwrap();
    } else {
        html.push_str(r#"<div class="review-history-list">"#);
        for row in rows {
            let date = text(&row["day"]);
            let trade = if row["traded"] == true {
                "有交易"
            } else {
                "观察日"
            };
            let count = row["violation_count"].as_u64().unwrap_or(0);
            let status = if count == 0 {
                "<span>未记录违规</span>".to_owned()
            } else {
                format!(r#"<span class="review-history-warning">{count} 项违规</span>"#)
            };
            let lesson = if string(&row["lesson"]).is_empty() {
                "查看这天的复盘".into()
            } else {
                text(&row["lesson"])
            };
            write!(html,r#"<button data-day="{date}"><strong>{date}</strong><span>{trade}</span>{status}<small>{} 个标的</small><p>{lesson}</p><svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg></button>"#,text(&row["symbol_count"])).unwrap();
        }
        html.push_str("</div>");
    }
    Value::String(html)
}

fn week(d: &Value) -> Value {
    let stats = &d["stats"];
    let mut cards = String::new();
    for (key, label) in [
        ("reviewed_days", "已复盘天数"),
        ("trading_days", "有交易天数"),
        ("clean_days", "未记录违规天数"),
        ("violation_days", "出现违规天数"),
    ] {
        write!(
            cards,
            "<div><strong>{}</strong><span>{label}</span></div>",
            text(&stats[key])
        )
        .unwrap();
    }
    let ranking = items(&stats["ranking"]);
    let count = |rule: &Value| rule["count"].as_u64().unwrap_or(0);
    let peak = ranking.iter().map(count).max().unwrap_or(1).max(1);
    let mut html = String::from(
        r#"<div class="review-section-heading"><h3>反复出现的问题</h3><span>本周 / 上周</span></div>"#,
    );
    if ranking.is_empty() {
        let msg = if stats["reviewed_days"] == 0 {
            "本周还没有复盘，先记录一天再回看。"
        } else {
            "本周尚未记录违规，继续保持。"
        };
        write!(html, r#"<div class="review-empty">{msg}</div>"#).unwrap();
    }
    let disabled = if d["saving"] == true { " disabled" } else { "" };
    for (i, r) in ranking.iter().enumerate() {
        let n = count(r);
        let width = n as f64 / peak as f64 * 100.;
        write!(html,r#"<div class="review-ranking-row"><span>{:02}</span><div><strong>{}</strong><div class="review-bar-track"><i style="width:{width}%"></i></div></div><b>{n}<small> / {}</small></b><button data-focus="{}"{disabled} title="将此纪律设为本周重点"><svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/></svg></button></div>"#,i+1,text(&r["title"]),text(&r["previous_count"]),text(&r["id"])).unwrap();
    }
    json!({"cards":cards,"ranking":html})
}

fn initial(d: &Value) -> Value {
    let entry = &d["entry"];
    if d["kind"] == "weekly" {
        return json!({"revision":entry["revision"],"focus_rule_id":entry["focus_rule_id"],"action":entry["action"],"summary":entry["summary"]});
    }
    if entry.is_null() {
        return json!({"revision":0,"traded":true,"violations":[],"symbols":[],"context":"","reason":"","lesson":"","plan":""});
    }
    let violations = items(&entry["violations"])
        .iter()
        .map(|v| &v["id"])
        .collect::<Vec<_>>();
    json!({"revision":entry["revision"],"traded":entry["traded"],"violations":violations,"symbols":entry["symbols"],
     "context":entry["context"],"reason":entry["reason"],"lesson":entry["lesson"],"plan":entry["plan"]})
}

fn request(d: &Value) -> Value {
    let market = query_field(string(&d["market"]));
    let key = query_field(string(&d["key"]));
    let path = match string(&d["kind"]) {
        "daily" => format!("days/{key}"),
        "weekly" => format!("weeks/{key}"),
        "rule" => format!("rules/{key}"),
        "addRule" => "rules".into(),
        "export" => "export".into(),
        _ => return Value::Null,
    };
    let method = match string(&d["kind"]) {
        "addRule" => "POST",
        "export" => "GET",
        _ => "PUT",
    };
    json!({"method":method,"path":format!("{path}?market={market}")})
}

// The request is scoped to one mounted market/date effect. Recheck edits at
// completion because the editor may have become dirty during the fetch.
fn refresh(d: &Value) -> Value {
    let background = d["background"] == true;
    if d["aborted"] == true || (background && d["editing"] == true) {
        return Value::Null;
    }
    if d["complete"] == true {
        return json!({"apply":d["resultMarket"]==d["market"] && d["resultDay"]==d["day"],"report":!background});
    }
    if d["pending"] == true || (background && d["hidden"] == true) {
        return Value::Null;
    }
    json!({"path":format!("dashboard?market={}&day={}",query_field(string(&d["market"])),query_field(string(&d["day"]))),"loading":!background})
}

// Only the originating visit may navigate, close a form or show a notice.
// A late ledger mutation can still refresh the same market's read-only list.
fn write_receipt(d: &Value) -> Value {
    let origin = &d["origin"];
    let current = &d["current"];
    let same_market = current.is_object() && origin["market"] == current["market"];
    let apply = same_market && origin == current && d["sameVisit"] == true;
    // A background refresh replaces the first page. Preserve all loaded
    // pages when a write from a closed editor finishes after "load more".
    let list = current["kind"] == "ledger"
        && current["form"].is_null()
        && current["record"] == ""
        && current["offset"].as_u64().unwrap_or(0) == 0;
    let reload = apply || (same_market && origin["kind"] == "ledger" && list);
    json!({"apply":apply,"reload":reload})
}

pub(super) fn dispatch(action: &str, d: &Value) -> Value {
    match action {
        "shift" => day(d)
            .and_then(|v| v.checked_add_signed(TimeDelta::try_days(d["offset"].as_i64()?)?))
            .map(|date| json!(date.to_string()))
            .unwrap_or_else(|| json!({"error":"无效复盘日期"})),
        "history" => history(d),
        "week" => week(d),
        "initial" => initial(d),
        "request" => request(d),
        "refresh" => refresh(d),
        "writeReceipt" => write_receipt(d),
        "failure" => {
            if d["detail"].is_string() {
                d["detail"].clone()
            } else if d["status"] == 422 {
                json!("请检查填写内容和长度")
            } else {
                json!(format!("读取或保存失败（{}），请重试", d["status"]))
            }
        }
        _ => Value::Null,
    }
}
