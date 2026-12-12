//! Shared transitions for watchlist, review, radar and scanner chart entries.
use crate::{
    chart_feed::long_period,
    scan_panel::{items, string},
};
use serde_json::{json, Value};

fn market(symbol: &str) -> &'static str {
    if symbol.starts_with("US.") {
        "US"
    } else {
        "CN"
    }
}
fn is_board(symbol: &str) -> bool {
    symbol
        .strip_prefix("US.BK")
        .or_else(|| symbol.strip_prefix("US.LIST"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}
fn focus(d: &Value) -> Value {
    let groups = items(&d["groups"]);
    let tiles = items(&d["tiles"]);
    let active = d["active"].as_u64().unwrap_or_default() as usize;
    let current = if active < tiles.len() { active } else { 0 };
    let tile = &d["tiles"][current];
    let symbol = string(&tile["symbol"]);
    let contract =
        tile["fillHistory"]["symbol"] == tile["symbol"] && tile["fillHistory"]["contract"] == true;
    let us = d["market"] == "US";
    let trading = us && !contract;
    let lock = contract || long_period(string(&tile["period"]));
    let group = |id: &Value| groups.iter().position(|g| g == id).unwrap_or_default();
    json!({"current":current,"selected":group(&d["selectedGroupId"]),"featured":group(&json!("featured")),
        "depth":!contract&&market(symbol)=="US","sessionLocked":lock,
        "session":if lock{"regular"}else{string(&d["mode"])},
        "quick":trading&&!is_board(symbol),"dock":trading&&d["secure"]==true,
        "hasCharts":tiles.iter().any(|t|!string(&t["symbol"]).is_empty())})
}
pub(super) fn layout_size(n: &Value) -> usize {
    match n.as_u64() {
        Some(n @ (1 | 2 | 4)) => n as usize,
        _ => 1,
    }
}
fn layout(d: &Value) -> Value {
    let layout = layout_size(&d["layout"]);
    let active = (d["active"].as_u64().unwrap_or_default() as usize).min(layout - 1);
    let fallback = d["symbol"]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or("US.SNDK");
    let count = d["count"].as_u64().unwrap_or_default() as usize;
    // Shrinking the grid hides its other slots without discarding their state.
    let append = (count..layout)
        .map(|i| json!({"symbol":fallback,"period":(["5m","15m","60m","1d"][i])}))
        .collect::<Vec<_>>();
    json!({"layout":layout,"active":active,"append":append})
}
fn patch(d: &Value) -> Value {
    let mut next = d["tile"].clone();
    let Some(tile) = next.as_object_mut() else {
        return Value::Null;
    };
    if !string(&d["patch"]["symbol"]).is_empty() {
        tile.remove("fillHistory");
    }
    if let Some(fields) = d["patch"].as_object() {
        tile.extend(fields.clone());
    }
    for field in items(&d["clear"]) {
        tile.remove(string(field));
    }
    next
}
fn open(d: &Value) -> Value {
    let symbol = string(&d["symbol"]);
    let target = market(symbol);
    let history = &d["fillHistory"];
    let mode = if d["review"] == true {
        if target == "US" && history.is_object() && history["contract"] != true {
            "all"
        } else {
            "regular"
        }
    } else {
        d["mode"].as_str().unwrap_or("regular")
    };
    let period = d["period"]
        .as_str()
        .or_else(|| history["period"].as_str())
        .unwrap_or("1d");
    json!({"market":target,"period":period,"mode":mode})
}
fn trading(d: &Value) -> Value {
    let action = string(&d["action"]);
    if d["secure"] == true {
        return if action == "strategy" {
            json!({"kind":"strategy"})
        } else {
            json!({"kind":"dock","product":if action=="options"{"options"}else{"stocks"}})
        };
    }
    let mut query = vec![("symbol", string(&d["symbol"])), ("intent", action)];
    if action == "strategy" {
        query.push(("strategy", "1"))
    }
    json!({"kind":"redirect","path":"/chart","query":query})
}
pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "focus" => focus(d),
        "layout" => layout(d),
        "patch" => patch(d),
        "open" => open(d),
        "market" => json!(market(string(&d["symbol"]))),
        "trade" => trading(d),
        _ => Value::Null,
    }
}
