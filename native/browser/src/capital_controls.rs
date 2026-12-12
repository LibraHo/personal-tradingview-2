//! Line sets, thresholds and the read schedule for the two capital overlays.
use crate::{chart_feed::daily_period, scan_panel::string};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

const FLOW: &[&str] = &["整体", "主力", "特大单", "大单", "中单", "小单"];
const VWAP: &[&str] = &["全部", "特大单", "大单", "中单", "小单"];

fn defaults(flow: bool, us: bool) -> Value {
    if flow {
        return json!({"display":"cumulative","lines":&FLOW[1..]});
    }
    let [small, medium, large] = if us {
        [10000, 50000, 200000]
    } else {
        [40000, 200000, 1000000]
    };
    json!({"small":small,"medium":medium,"large":large,"direction":"all","lines":VWAP})
}

fn thresholds(p: &Value) -> bool {
    let [Some(small), Some(medium), Some(large)] =
        ["small", "medium", "large"].map(|k| p[k].as_f64())
    else {
        return false;
    };
    0.0 < small && small < medium && medium < large && large <= 1e12
}

fn settings(flow: bool, us: bool, params: &Value, editing: bool) -> Result<Value, &'static str> {
    let mut p = defaults(flow, us);
    if let Some(obj) = params.as_object() {
        p.as_object_mut().unwrap().extend(obj.clone());
    } else if !editing {
        return Err("资金指标参数 JSON 无效");
    }
    let labels = if flow { FLOW } else { VWAP };
    let valid = p["lines"]
        .as_array()
        .is_some_and(|lines| lines.iter().all(|v| labels.contains(&string(v))));
    if editing {
        if !valid {
            p["lines"] = defaults(flow, us)["lines"].take()
        }
        return Ok(p);
    }
    if flow {
        if !matches!(string(&p["display"]), "cumulative" | "delta") {
            return Err("资金显示方式参数无效");
        }
    } else {
        if !thresholds(&p) {
            return Err("分类金额门槛须递增且大于零");
        }
        if !matches!(string(&p["direction"]), "all" | "buy" | "sell") {
            return Err("成交方向参数无效");
        }
    }
    if !valid {
        return Err("资金指标线条参数无效");
    }
    Ok(p)
}

// Weekly candles start on Monday. A partial first week/month must stay
// blank for official totals, even when its other dates have data.
fn groups(period: &str, dates: &Value) -> Value {
    let mut keys = std::collections::BTreeMap::new();
    let rows = crate::scan_panel::items(dates)
        .iter()
        .map(|value| {
            let day = string(value);
            let date = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok();
            let start = date.and_then(|date| match period {
                "1w" => date.checked_sub_days(chrono::Days::new(
                    date.weekday().num_days_from_monday() as u64,
                )),
                "1mo" => date.with_day(1),
                _ => Some(date),
            });
            let key = start
                .map(|d| d.to_string())
                .unwrap_or_else(|| day.to_owned());
            let n = keys.len();
            let index = keys.entry(key).or_insert(n);
            (*index, start < date)
        })
        .collect::<Vec<_>>();
    json!(rows)
}

pub(super) fn view(d: &Value) -> Value {
    let flow = d["name"] == "CAPITAL_FLOW";
    let us = string(&d["symbol"]).starts_with("US.");
    let period = string(&d["period"]);
    match string(&d["op"]) {
        "groups" => groups(period, &d["dates"]),
        "catalog" => json!({"CAPITAL_FLOW":FLOW,"CLASSIFIED_VWAP":VWAP}),
        "defaults" => defaults(flow, us),
        "thresholds" => json!(thresholds(&d["params"])),
        "poll" => json!(if !daily_period(us, period)
            && crate::scan_panel::items(&d["names"])
                .iter()
                .any(|v| v == "CLASSIFIED_VWAP")
        {
            1000
        } else {
            30000
        }),
        "projection" => {
            let long = crate::chart_feed::long_period(period) || d["label"] == "date";
            let vwap = !flow;
            let seconds = period
                .strip_suffix('m')
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1)
                * 60;
            let grouping = matches!(period, "1w" | "1mo");
            json!({"long":long,"vwap":vwap,"daily":vwap&&long,"grouping":grouping,
                "delta":flow&&d["display"]=="delta","shift":vwap&&!long&&d["label"]=="end","seconds":seconds})
        }
        op => {
            let p = match settings(flow, us, &d["params"], op == "edit") {
                Ok(p) => p,
                Err(error) => return json!({"error":error}),
            };
            if op != "request" {
                return json!({"params":p});
            }
            let daily = daily_period(us, period);
            let (path, query) = if flow {
                (
                    "/api/capital-flow",
                    json!([["cycle", if daily { "day" } else { "intraday" }]]),
                )
            } else {
                (
                    "/api/classified-vwap",
                    json!(["small", "medium", "large", "direction"].map(|k| json!([k, p[k]]))),
                )
            };
            json!({"path":path,"query":query})
        }
    }
}
