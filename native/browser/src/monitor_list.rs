//! Project task rows once per refresh. Search uses display names as well as
//! codes. The host supplies numeric Chinese collation ranks for labels.
use crate::{
    monitor_status::{last_result, monitor_state},
    scan_history::{text, truth},
    scan_panel::{items, market, string},
};
use serde_json::{json, Value};

pub(super) fn scope_label(scope: &Value, groups: &Value, names: &Value) -> String {
    let codes = items(&scope["symbols"]);
    if !codes.is_empty() {
        return codes
            .iter()
            .map(|code| {
                let id = string(code);
                let label = string(&names[id]);
                if label.is_empty() || label == id {
                    id.to_owned()
                } else {
                    format!("{label} {id}")
                }
            })
            .collect::<Vec<_>>()
            .join("、");
    }
    let ids = items(&scope["groups"]);
    if !ids.is_empty() {
        return ids
            .iter()
            .map(|key| {
                let id = string(key);
                let plain = id
                    .strip_prefix("US:")
                    .or_else(|| id.strip_prefix("CN:"))
                    .unwrap_or(id);
                items(groups)
                    .iter()
                    .find(|g| g["id"] == id || g["id"] == plain)
                    .map(|g| string(&g["name"]))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(id)
            })
            .collect::<Vec<_>>()
            .join("、");
    }
    if scope["kind"] == "favorites" {
        "雷达收藏"
    } else {
        "全部自选"
    }
    .into()
}

pub(super) fn view(d: &Value) -> Value {
    let term = string(&d["query"]).trim().to_lowercase();
    let mut counts = [0usize; 5];
    let filters = [
        ("all", "全部"),
        ("enabled", "已启用"),
        ("paused", "已暂停"),
        ("ended", "已失效"),
        ("issue", "最近异常"),
    ];
    let mut rows = vec![];
    let mut detail = String::new();
    for (index, task) in items(&d["tasks"]).iter().enumerate() {
        let target = &task["plan"]["scope"];
        let scope = scope_label(target, &d["groups"], &d["names"]);
        if task["id"] == d["detail"] {
            detail = scope.clone();
        }
        let state = monitor_state(task, market(target), &d["clocks"]);
        let last = last_result(task);
        let enabled = truth(&task["enabled"]);
        let ended = state[1] == "ended";
        let flags = [
            true,
            enabled,
            !enabled && !ended,
            ended,
            matches!(string(&last[1]), "warning" | "error"),
        ];
        let mut keep = false;
        for (i, (key, _)) in filters.iter().enumerate() {
            if flags[i] {
                counts[i] += 1;
                keep |= d["filter"] == *key;
            }
        }
        if !keep {
            continue;
        }
        let name = text(&task["name"]);
        if !term.is_empty()
            && !format!("{name} {scope} {}", text(&task["plan"]["name"]))
                .to_lowercase()
                .contains(&term)
        {
            continue;
        }
        rows.push(json!({"index":index,"scope":scope,"state":{"label":state[0],"kind":state[1],"detail":state[2]},
            "last":{"label":last[0],"tone":last[1],"time":last[2],"jobId":last[3]}}));
    }
    let options = filters
        .iter()
        .zip(counts)
        .map(|((key, label), count)| json!({"key":key,"label":label,"count":count}))
        .collect::<Vec<_>>();
    json!({"rows":rows,"filters":options,"detail":detail})
}

pub(super) fn page(d: &Value) -> Value {
    let rows = items(&d["rows"]);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let sort = &d["sort"];
    if !sort.is_null() {
        order.sort_by(|&a, &b| {
            let rank = |i: usize| rows[i]["rank"].as_f64().unwrap_or_default();
            let cmp = rank(a).total_cmp(&rank(b));
            if sort["ascending"] == true {
                cmp
            } else {
                cmp.reverse()
            }
        });
    } else if truth(&d["newest"]) {
        if let Some(i) = rows.iter().position(|r| r["id"] == d["newest"]) {
            order[..=i].rotate_right(1);
        }
    }
    let count = order.len();
    let page = (d["page"].as_u64().unwrap_or_default() as usize).min(count.saturating_sub(1) / 20);
    let start = page * 20;
    let end = (start + 20).min(count);
    json!({"indexes":order[start..end],"currentPage":page,"start":start+1,"end":end,"total":count,"paging":count>20})
}

pub(super) fn change(d: &Value) -> Value {
    let id = string(&d["id"]);
    let (action, verb) = match string(&d["op"]) {
        "start" => ("start", "恢复"),
        "pause" => ("pause", "暂停"),
        "delete" => ("delete", "删除"),
        "toggle" if d["enabled"] == true => ("pause", "暂停"),
        "toggle" => ("start", "恢复"),
        _ => return Value::Null,
    };
    let (path, method) = if action == "delete" {
        (format!("monitors/{id}"), "DELETE")
    } else {
        (format!("monitors/{id}/{action}"), "POST")
    };
    let name = string(&d["name"]);
    let message = if truth(&d["stock"]) {
        format!("已{verb}「{name}」。")
    } else {
        format!("已{verb}监控「{name}」")
    };
    json!({"path":path,"method":method,"message":message})
}
