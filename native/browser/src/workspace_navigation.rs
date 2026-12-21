//! Restore from a legacy single-market workspace or the two-market format.
//! Only structural metadata crosses this boundary: drawing objects, names and
//! custom scripts remain in the original host snapshot.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn restore(d: &Value) -> Value {
    if d["valid"] != true {
        return json!({"error":"工作区数据无效"});
    }
    let us = if d["us"] == true { 1 } else { 0 };
    let cn = 2;
    let remote = ["US", "CN"]
        .into_iter()
        .zip(["us", "cn"])
        .filter_map(|(market, key)| (d[key] == true).then_some(market))
        .collect::<Vec<_>>();
    json!({"activeMarket":if d["activeMarket"]=="CN"{"CN"}else{"US"},
        "US":us,"CN":cn,"remote":remote})
}

fn navigate(d: &Value) -> Value {
    let current = string(&d["current"]);
    let next = string(&d["next"]);
    let action = string(&d["action"]);
    let changed = action == "market" && d["market"] != d["next"];
    let page = match action {
        "market" if changed && current == "flow" => "chart",
        "import" if next == "CN" && current == "flow" => "chart",
        "scan" => "scanner",
        "board" => "emotion",
        "tab" => match next {
            "chart" | "radar" | "emotion" | "scanner" | "api" | "review" | "desk" | "paper" => next,
            "flow" if d["market"] == "US" => "flow",
            _ => current,
        },
        _ => current,
    };
    // Opening a specific board or scan scope keeps the caller's selection.
    // Selecting the same page from navigation intentionally clears it.
    json!({"page":page,"changeMarket":changed,
        "clearScan":action=="market" || (action=="tab"&&next=="scanner"),
        "clearBoard":action=="tab"&&next=="emotion"})
}

// Import is a server-side merge. Its workspace can predate local edits to
// charts and other groups, so only adopt rows owned by the requested feed.
// Row indices keep labels (including unpaired UTF-16 units) in the host.
fn imported(d: &Value) -> Value {
    let prefixes: Vec<_> = items(&d["providers"])
        .iter()
        .filter_map(Value::as_str)
        .map(|name| {
            if name == "opend" {
                "moomoo-".to_owned()
            } else {
                format!("feed-{name}-")
            }
        })
        .collect();
    let keyed = |key: &str| {
        items(&d[key])
            .iter()
            .enumerate()
            .map(|(i, g)| (string(&g["id"]), (i, items(&g["symbols"]))))
            .collect::<HashMap<_, _>>()
    };
    let before = keyed("before");
    let local = keyed("local");
    let mut edits = Vec::new();
    for (remote, row) in items(&d["remote"]).iter().enumerate() {
        let id = string(&row["id"]);
        if !prefixes.iter().any(|prefix| {
            id.strip_prefix(prefix)
                .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        }) {
            continue;
        }
        let Some(&(index, current)) = local.get(id) else {
            if !before.contains_key(id) {
                edits.push(json!({"remote":remote}));
            }
            continue;
        };
        let old = before.get(id).map_or(&[][..], |(_, codes)| *codes);
        let original: HashSet<_> = old.iter().map(string).collect();
        let present: HashSet<_> = current.iter().map(string).collect();
        let mut seen = HashSet::new();
        let merged: Vec<_> = items(&row["symbols"])
            .iter()
            .map(string)
            .filter(|s| !original.contains(s) || present.contains(s))
            .chain(current.iter().map(string).filter(|s| !original.contains(s)))
            .filter(|s| seen.insert(*s))
            .collect();
        edits.push(json!({"index":index,"symbols":merged}));
    }
    Value::Array(edits)
}

fn panel(d: &Value) -> Value {
    let view = string(&d["view"]);
    let market = string(&d["market"]);
    let ids = items(&d["ids"]);
    let favorites: Vec<_> = ids
        .iter()
        .enumerate()
        .filter_map(|(i, id)| (id == "radar-favorites").then_some(i))
        .collect();
    let scanner: Vec<_> = ids
        .iter()
        .map(|id| format!("{market}:{}", string(id)))
        .collect();
    let scope = d["selection"]
        .as_str()
        .filter(|s| !s.is_empty())
        .filter(|_| d["origin"].is_null() || d["origin"] == market);
    let board = string(&d["board"]);
    let board_market = if board.starts_with("US.") { "US" } else { "CN" };
    json!({"showReview":view=="review","showApi":view=="api","showScanner":view=="scanner",
        "showRadar":matches!(view,"radar"|"emotion"),"showFlow":view=="flow"&&market=="US",
        "showBoard":market==board_market&&!board.is_empty(),"favorites":favorites,
        "scanner":scanner,"initialScope":scope,"scannerKey":format!("{market}:{}",scope.unwrap_or("watchlists"))})
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "restore" => restore(d),
        "import" => imported(d),
        "navigate" => navigate(d),
        "panel" => panel(d),
        "strategy" => strategy(d),
        "scan" => json!(format!("radar-selection-{}", d["now"])),
        _ => Value::Null,
    }
}

// Keep the form and the journal preview on the same field definitions.
fn strategy(d: &Value) -> Value {
    let groups = [
        ("hold", "仓位与精力", &["底仓（股）", "做 T（股）", "可看盘时段", "无法看盘时的安排"][..]),
        ("open", "低开与破位", &["复查时间", "确认周期", "防守价", "守住时", "跌破时", "收回后再跌破时"][..]),
        ("buy", "接回与放弃", &["接回条件", "最高接回价", "防守价", "第一压力", "股数上限", "扣费后最低 R", "放弃条件"][..]),
        ("break", "突破与回踩", &["关键位置", "确认条件", "回踩要求", "计划仓位", "失效条件"][..]),
    ];
    let mut form = Vec::new();
    let mut lines = Vec::new();
    let symbol = string(&d["symbol"]).trim();
    let selected = string(&d["kind"]);
    for (key, title, labels) in groups {
        if key != selected && !(selected == "day" && key != "break") {
            continue;
        }
        let mut fields = Vec::new();
        let mut entries = Vec::new();
        for (i, label) in labels.iter().enumerate() {
            let id = format!("{key}{i}");
            let value = string(&d["values"][&id]).trim();
            if !value.is_empty() {
                entries.push(format!("{label} {value}"));
            }
            fields.push(json!({"id":id,"label":label}));
        }
        if !entries.is_empty() {
            lines.push(format!("【{title}】{}", entries.join("，")));
        }
        form.push(json!({"title":title,"fields":fields}));
    }
    let text = if lines.is_empty() || symbol.is_empty() {
        String::new()
    } else {
        format!("{symbol}\n{}", lines.join("\n"))
    };
    json!({"groups":form,"text":text})
}
