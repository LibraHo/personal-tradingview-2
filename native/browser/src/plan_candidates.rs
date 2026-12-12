//! Plan form availability and candidate-price groups. Only metadata crosses
//! this boundary; candles and the original condition objects stay in the chart.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
use std::collections::HashMap;

fn fields(d: &Value) -> Value {
    let cn = d["market"] == "CN";
    let strategy = string(&d["strategy"]);
    let strategy = match strategy {
        "limit_up" | "news" | "other" => strategy,
        _ => "indicator",
    };
    let auto = d["structureMode"] == "auto";
    let mut levels = Vec::new();
    if !auto {
        levels.extend([
            ("platform_high", "前期平台上沿"),
            ("platform_low", "前期平台下沿"),
        ]);
    }
    levels.extend([
        ("gap_up", "前期向上缺口"),
        ("gap_down", "前期向下缺口"),
        ("take_profit", "止盈位"),
    ]);
    let strategies = ["indicator", "limit_up", "news", "other"]
        .into_iter()
        .filter(|key| cn || *key != "limit_up")
        .collect::<Vec<_>>();
    json!({"strategy":strategy,"strategies":strategies,"board":strategy=="limit_up",
        "indicatorEntry":strategy=="indicator","autoStructure":auto,"levelFields":levels,
        "currency":if cn{"金额单位为人民币"}else{"金额单位为美元"},
        "sessions":!cn,"positiveMin":"0.00000001","positionMin":"0.01","positionMax":100})
}

fn availability(d: &Value) -> Value {
    let current = d["key"] == d["current"];
    let available = items(&d["available"]);
    let estimates = items(&d["periods"])
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (current && available.contains(p)).then_some(i))
        .collect::<Vec<_>>();
    json!({"current":current,"estimates":estimates,
        "references":current&&d["board"]!=true,
        "follow":current&&d["following"]==true})
}

fn groups(d: &Value) -> Value {
    let mut groups = Vec::new();
    let mut add = |name: &str, kind: &str, indexes: Vec<usize>| {
        if !indexes.is_empty() {
            groups
                .push(json!({"name":name,"kind":kind,"indexes":indexes,"open":kind=="structure"}));
        }
    };
    add(
        "结构高低与平台",
        "structure",
        (0..items(&d["structure"]).len()).collect(),
    );
    if d["auto"] != true && d["period"] == d["reference"] {
        let recorded = items(&d["recorded"])
            .iter()
            .enumerate()
            .filter_map(|(i, price)| price.as_f64().filter(|v| *v != 0.).map(|_| i))
            .collect();
        add("已记录的结构价位", "recorded", recorded);
    }
    let mut lines = Vec::new();
    let mut signals = Vec::new();
    let mut defenses = Vec::new();
    let mut first = HashMap::new();
    let mut track = Vec::new();
    for (i, row) in items(&d["references"]).iter().enumerate() {
        match row["source"].as_str() {
            Some("SIXPULSE") => signals.push(i),
            Some(_) => lines.push(i),
            None => defenses.push(i),
        }
        // Duplicate labels inherit the first reference's original condition.
        track.push(*first.entry(string(&row["label"])).or_insert(i));
    }
    add("均线与通道", "reference", lines);
    add("信号触发价", "reference", signals);
    add("波动与防守", "reference", defenses);
    json!({"groups":groups,"track":track})
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "fields" => fields(d),
        "availability" => availability(d),
        "groups" => groups(d),
        _ => Value::Null,
    }
}
