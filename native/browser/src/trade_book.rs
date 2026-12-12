//! Browser ledger queries, linking decisions, manual records and group revisions.
use crate::{
    plan_import,
    review::trim,
    scan_panel::{items, query_field, string},
};
use chrono::{Days, NaiveDate};
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};

fn direction(side: &str) -> &'static str {
    if side.starts_with("SELL") {
        "SELL"
    } else {
        "BUY"
    }
}
fn broker(d: &Value) -> Value {
    let status = &d["status"];
    let provider = match string(&status["provider"]) {
        "opend" => "OpenD",
        "disabled" | "" => "券商",
        p => p,
    };
    let state = string(&status["state"]);
    let active = matches!(state, "running" | "queued");
    let pending = d["pending"] == true || active;
    let disabled = pending || state == "disabled";
    let message = match string(&status["message"]) {
        "" => match state {
            "disabled" => "当前未启用券商账户归档",
            "queued" => "已加入同步队列",
            "running" => "正在读取券商记录",
            "ready" => "最近一次同步完成",
            "error" => "同步失败",
            _ => "等待首次同步",
        },
        s => s,
    };
    let today = string(&d["today"]);
    let start = string(&d["start"]);
    let end = string(&d["end"]);
    let limit = NaiveDate::parse_from_str(start, "%Y-%m-%d")
        .ok()
        .and_then(|s| s.checked_add_days(Days::new(89)))
        .map(|v| v.to_string());
    let last = limit.as_deref().unwrap_or(today).min(today);
    let valid = limit.is_some()
        && end >= start
        && end <= last
        && NaiveDate::parse_from_str(end, "%Y-%m-%d").is_ok();
    let history = format!(
        "broker/sync?start={}&end={}",
        query_field(start),
        query_field(end)
    );
    json!({"interval":if active{2500}else{15000},"provider":provider,"message":message,
      "changed":d.get("last").is_some() && status["last_success"]!=d["last"],
      "label":if pending{"同步中…"}else{"立即同步"},"lastDay":last,
      "current":if disabled{None}else{Some("broker/sync")},"history":if disabled||!valid{None}else{Some(history)}})
}

fn book_path(d: &Value) -> Value {
    let offset = d["offset"].as_u64().unwrap_or(0);
    let symbol = string(&d["symbol"]);
    if d["link"] == true {
        return json!(format!(
            "book?symbol={}&limit=200&offset={offset}",
            query_field(symbol)
        ));
    }
    let mut query = format!("book?limit=100&offset={offset}");
    if !symbol.is_empty() {
        query.push_str("&symbol=");
        query.push_str(&query_field(symbol))
    }
    if let Some(kind @ ("option" | "stock")) = d["asset"].as_str() {
        query.push_str("&kind=");
        query.push_str(kind)
    }
    json!(query)
}

// Return row indices, so large plan histories stay in JS and original objects
// remain available to form controls, including on duplicate IDs across pages.
fn merge(d: &Value) -> Value {
    let mut seen = IndexMap::new();
    for (i, key) in items(&d["ids"]).iter().enumerate() {
        seen.insert(string(key), i);
    }
    json!(seen.into_values().collect::<Vec<_>>())
}

fn view(d: &Value) -> Value {
    let asset = string(&d["asset"]);
    let mut accounts = IndexSet::new();
    for row in items(&d["accounts"]).iter().chain(items(&d["fills"])) {
        accounts.insert(string(&row["account"]));
    }
    let visible = |key: &str| {
        items(&d[key])
            .iter()
            .enumerate()
            .filter(|(_, r)| asset == "all" || r["kind"] == asset)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    let current = string(&d["currentSymbol"]);
    let mut symbol = string(&d["symbol"]);
    if symbol.is_empty() && (d["market"] == "US") == current.starts_with("US.") {
        symbol = current
    }
    json!({"accounts":accounts,"fills":visible("fills"),"positions":visible("positions"),"symbol":symbol})
}

fn candidates(d: &Value) -> Value {
    let side = string(&d["side"]);
    let symbol = string(&d["symbol"]);
    let mut fills = Vec::new();
    let mut plans = Vec::new();
    for (i, f) in items(&d["fills"]).iter().enumerate() {
        if f["symbol"] != symbol {
            continue;
        }
        let selectable = if d["link"] == true {
            string(&f["plan_id"]).is_empty()
                && f["broker_status"] != "CANCELLED"
                && direction(string(&f["side"])) == side
        } else {
            f["id"] != d["id"] && f["account"] == d["account"]
        };
        if selectable {
            fills.push(i)
        }
    }
    for (i, p) in items(&d["plans"]).iter().enumerate() {
        if p["symbol"] == symbol && (side.is_empty() || p["side"] == direction(side)) {
            plans.push(i)
        }
    }
    json!({"fills":fills,"plans":plans})
}

fn group(d: &Value) -> Value {
    let mut group = items(&d["group"]).to_vec();
    let mut versions = d["versions"].clone();
    if versions.is_null() {
        group.retain(|id| id != &d["id"]);
        versions = json!({});
        for row in items(&d["fills"]) {
            versions[string(&row["id"])] = row["revision"].clone();
        }
    } else if d["checked"] == true {
        if !group.contains(&d["id"]) {
            group.push(d["id"].clone())
        }
        versions[string(&d["id"])] = d["revision"].clone();
    } else {
        group.retain(|id| id != &d["id"])
    }
    json!({"group":group,"versions":versions})
}

fn review(d: &Value) -> Value {
    let mut revisions = json!({});
    for id in items(&d["group"]).iter().chain(items(&d["previous"])) {
        if let Some(revision) = d["versions"].get(string(id)) {
            revisions[string(id)] = revision.clone()
        }
    }
    let s = |k: &str| trim(string(&d["form"][k]));
    let plan = s("plan_id");
    json!({"path":format!("fills/{}/review",query_field(string(&d["id"]))),"method":"PUT",
        "body":{"revision":d["revision"],"plan_id":if plan.is_empty(){None}else{Some(plan)},
          "execution":s("execution"),"quality":s("quality"),"note":s("note"),"group_ids":d["group"],"group_revisions":revisions}})
}

fn entry(d: &Value) -> Value {
    let market = string(&d["market"]);
    let symbol = match plan_import::symbol(&d["symbol"], market) {
        Ok(v) => v,
        Err(msg) => return json!({"error":msg}),
    };
    let s = |k: &str| trim(string(&d["form"][k]));
    let numeric = |k: &str| s(k).parse::<f64>().ok().filter(|n| n.is_finite());
    let mut row = json!({"symbol":symbol,"kind":d["kind"],"qty":numeric("qty")});
    if d["kind"] == "option" {
        row["code"] = json!(s("code").to_uppercase());
        row["expiry"] = json!(s("expiry"));
        row["strike"] = json!(numeric("strike"));
        row["right"] = json!(s("right"));
    } else {
        row["code"] = json!(symbol)
    }
    if d["mode"] == "holding" {
        if !s("cost").is_empty() {
            row["cost"] = json!(numeric("cost"))
        }
        return json!({"path":"positions","method":"POST","body":{"account":s("account"),"as_of":d["at"],
            "complete":false,"source":"manual","rows":[row]}});
    }
    row["account"] = json!(s("account"));
    row["at"] = d["at"].clone();
    row["price"] = json!(numeric("price"));
    row["side"] = json!(s("side"));
    row["request_id"] = d["key"].clone();
    row["manual_confirm"] = json!(market == "US");
    if !s("broker_id").is_empty() {
        row["broker_id"] = json!(s("broker_id"))
    }
    if !string(&d["selectedPlan"]).is_empty() {
        row["plan_id"] = d["selectedPlan"].clone()
    }
    json!({"path":"fills","method":"POST","body":row})
}

fn wall(d: &Value) -> Value {
    let raw = trim(string(&d["wall"]));
    let normalized = if raw.len() == 16 {
        format!("{raw}:00")
    } else {
        raw.into()
    };
    let offsets: &[&str] = if d["market"] == "CN" {
        &["+08:00"]
    } else {
        &["-04:00", "-05:00"]
    };
    let candidates = offsets
        .iter()
        .map(|offset| format!("{normalized}{offset}"))
        .collect::<Vec<_>>();
    json!({"normalized":normalized,"candidates":candidates})
}

pub(super) fn dispatch(d: &Value) -> Value {
    let id = query_field(string(&d["id"]));
    let kind = string(&d["kind"]);
    match string(&d["action"]) {
        "broker" => broker(d),
        "query" => book_path(d),
        "detail" => json!(format!(
            "{}/{id}",
            if kind == "plan" { "plans" } else { "fills" }
        )),
        "backlinks" => json!(format!("backlinks?kind={kind}&id={id}")),
        "merge" => merge(d),
        "view" => view(d),
        "candidates" => candidates(d),
        "group" => group(d),
        "review" => review(d),
        "entry" => entry(d),
        "link" => json!({"path":format!("plans/{id}/fills/{}",query_field(string(&d["fill"]))),
           "method":if d["unlink"]==true{"DELETE"}else{"PUT"},"body":{"revision":d["revision"]}}),
        "reconcile" => {
            let source = string(&d["source"]);
            let (manual, broker) = if source == "opend" || source.starts_with("broker:") {
                (&d["other"], &d["id"])
            } else {
                (&d["id"], &d["other"])
            };
            json!({"path":"reconcile","method":"POST","body":{"manual_id":manual,"broker_fill_id":broker}})
        }
        "wall" => wall(d),
        "absolute" => {
            let hits = items(&d["dates"])
                .iter()
                .filter(|date| date["local"] == d["normalized"])
                .collect::<Vec<_>>();
            if hits.len() == 1 {
                hits[0]["iso"].clone()
            } else {
                json!({"error":"此市场时间无效或处于夏令时重复时段，请核对成交时间和时区。"})
            }
        }
        _ => Value::Null,
    }
}
