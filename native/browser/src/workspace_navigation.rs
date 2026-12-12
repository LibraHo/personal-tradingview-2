//! Restore from a legacy single-market workspace or the two-market format.
//! Only structural metadata crosses this boundary: drawing objects, names and
//! custom scripts remain in the original host snapshot.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};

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
            "chart" | "radar" | "emotion" | "scanner" | "api" | "review" => next,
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
        .unwrap_or("watchlists");
    let board = string(&d["board"]);
    let board_market = if board.starts_with("US.") { "US" } else { "CN" };
    json!({"showReview":view=="review","showApi":view=="api","showScanner":view=="scanner",
        "showRadar":matches!(view,"radar"|"emotion"),"showFlow":view=="flow"&&market=="US",
        "showBoard":market==board_market&&!board.is_empty(),"favorites":favorites,
        "scanner":scanner,"scannerKey":format!("{market}:{scope}")})
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "restore" => restore(d),
        "navigate" => navigate(d),
        "panel" => panel(d),
        "scan" => json!(format!("radar-selection-{}", d["now"])),
        _ => Value::Null,
    }
}
