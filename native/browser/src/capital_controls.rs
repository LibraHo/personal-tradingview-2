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

// A failed read may keep the previous sample only for the same request.
// A stale response is itself a valid sample and carries its own warning.
fn reply(d: &Value) -> Value {
    if d["ok"] == true && d["points"] == true {
        let warning = if d["stale"] == true {
            d["error"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("资金流更新暂停，保留上次结果")
        } else {
            ""
        };
        return json!({"source":"sample","error":warning});
    }
    let message = d["failure"]
        .as_str()
        .or_else(|| d["detail"].as_str())
        .unwrap_or("资金指标读取失败");
    json!({"source":if d["same"]==true{"prior"}else{"none"},"error":message})
}

// A separate VWAP pane can show the unadjusted quote as a reference.
// The first selected data line gets an axis label in catalog order, even
// when the user's selection array is reordered.
fn pane(d: &Value, flow: bool, us: bool, period: &str) -> Value {
    let separate = d["target"].as_u64().is_some_and(|n| n > 0);
    let adjusted = !matches!(string(&d["basis"]), "" | "none");
    let issue = if !flow && !separate && adjusted {
        "当前复权行情无法直接叠加，请在指标设置中改为独立副图"
    } else {
        ""
    };
    let price_format = if flow {
        json!({"type":"volume"})
    } else {
        json!({"type":"price","precision":3,"minMove":0.001})
    };
    let chosen = crate::scan_panel::items(&d["lines"]);
    let markers = daily_period(us, period);
    let mut first = true;
    let mut lines = Vec::new();
    for &label in if flow { FLOW } else { VWAP } {
        let visible = chosen.iter().any(|name| name == label);
        lines.push(json!({"label":label,"reference":false,"visible":visible,
            "lastValueVisible":visible && first,"pointMarkersVisible":markers}));
        first &= !visible;
    }
    if !flow {
        let price = d["currentPrice"].as_f64().filter(|p| separate && *p > 0.);
        lines.push(
            json!({"label":"现价","reference":true,"price":price,"visible":price.is_some(),
            "lastValueVisible":price.is_some(),"pointMarkersVisible":false}),
        );
    }
    json!({"lines":lines,"priceFormat":price_format,"issue":issue})
}

fn readout(d: &Value, flow: bool, us: bool, period: &str) -> Value {
    let daily = daily_period(us, period);
    let usd = d["currency"] == "USD";
    let title = if flow {
        let label = if d["cycle"] == "day" {
            match period {
                "1w" => "周净流入",
                "1mo" => "月净流入",
                _ => "日净流入",
            }
        } else if d["display"] == "delta" {
            "单根净流入"
        } else {
            "当日累计"
        };
        format!("资金流 · {label} · 官方")
    } else {
        let side = match string(&d["direction"]) {
            "buy" => "主动买入",
            "sell" => "主动卖出",
            _ => "全部方向",
        };
        format!("分类 VWAP · {side}")
    };
    let days = d["days"].as_u64().unwrap_or(0);
    let issue = string(&d["issue"]);
    let error = string(&d["error"]);
    let (role, message) = if !issue.is_empty() {
        (Some("alert"), issue.to_owned())
    } else if d["received"] != true {
        (Some("status"), "正在读取…".to_owned())
    } else if !error.is_empty() {
        (Some("alert"), error.to_owned())
    } else if d["points"].as_u64().unwrap_or(0) == 0 && !(daily && days > 0) {
        (Some("status"), "暂无符合口径的成交数据".to_owned())
    } else if d["hover"] == -1 {
        (None, "所指位置暂无指标数据".to_owned())
    } else if let Some(date) = d["date"].as_str() {
        let unit = if !flow {
            "不复权成交价"
        } else if usd {
            "万美元"
        } else {
            "万元人民币"
        };
        (None, format!("{date} · {unit}"))
    } else {
        (
            None,
            format!(
                "已取得 {} 数据，当前图表无对应数据点",
                string(&d["tradeDate"])
            ),
        )
    };
    let coverage = if flow || d["sample"] != true {
        Value::Null
    } else if daily {
        json!({"text":format!("局部样本 · 已采集 {days} 个交易日 · 缺失日期留空，非完整周期均价")})
    } else {
        let mut suffix = format!(" · {} 笔", d["count"].as_u64().unwrap_or(0));
        if let Some(excluded) = d["excluded"].as_u64().filter(|n| *n > 0) {
            suffix.push_str(&format!(" · 已过滤 {excluded} 笔"));
        }
        if d["gap"] == true {
            suffix.push_str(" · 发现缺口，已重新累计")
        }
        suffix.push_str(if usd {
            " · 美东时间"
        } else {
            " · 北京时间"
        });
        json!({"zone":if us{"America/New_York"}else{"Asia/Shanghai"},"prefix":"局部累计 · ","suffix":suffix})
    };
    json!({"title":title,"label":if flow{"资金流数据状态"}else{"分类 VWAP 数据状态"},
        "divisor":if flow{10000}else{1},"digits":if flow{2}else{4},"coverage":coverage,
        "message":message,"role":role})
}

pub(super) fn view(d: &Value) -> Value {
    let flow = d["name"] == "CAPITAL_FLOW";
    let us = string(&d["symbol"]).starts_with("US.");
    let period = string(&d["period"]);
    match string(&d["op"]) {
        "reply" => reply(d),
        // One schedule per URL. A denied tick stream must not throttle a
        // different feed, or retry every second alongside a healthy VWAP.
        "schedule" => {
            let minimum = d["interval"].as_u64().unwrap_or(30_000);
            let retry = d["retry"].as_u64().unwrap_or(0).min(i32::MAX as u64);
            let wait = match d["status"].as_u64().unwrap_or(0) {
                401 | 403 | 429 => retry.max(30_000),
                503 => retry.max(5_000),
                _ if d["ok"] != true => 5_000,
                _ => 0,
            };
            json!({"delay":wait.max(minimum),"hold":wait,"timeout":30_000})
        }
        "pane" => pane(d, flow, us, period),
        "readout" => readout(d, flow, us, period),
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
