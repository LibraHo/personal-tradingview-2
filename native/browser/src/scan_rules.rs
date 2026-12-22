//! Shared condition language for saved plans, stock watch and scan results.
use crate::{
    analytics_view::number,
    scan_history::{text, truth},
    scan_panel::string,
};
use serde_json::Value;
use std::fmt::Write;

pub(super) fn period(p: &str) -> String {
    match p {
        "1d" => "日线".into(),
        "1w" => "周线".into(),
        "1mo" => "月线".into(),
        _ => p.replacen('m', " 分钟", 1),
    }
}
pub(super) fn line(key: &str) -> &str {
    match key {
        "main" => "数值",
        "REDS" => "红灯数",
        "GREENS" => "绿灯数",
        "close" => "收盘价",
        "open" => "开盘价",
        "high" => "最高价",
        "low" => "最低价",
        "volume" => "成交量",
        "average" => "平均成交量",
        "macd" => "DIF",
        "signal" => "DEA",
        "hist" => "柱值",
        "upper" => "上轨",
        "mid" => "中轨",
        "lower" => "下轨",
        "B1_LOCKED" => "一买锁定", "B2_LOCKED" => "二买锁定",
        "B2S_LOCKED" => "类二买锁定", "B3_LOCKED" => "三买锁定",
        "S1_LOCKED" => "一卖锁定", "S2_LOCKED" => "二卖锁定",
        "S2S_LOCKED" => "类二卖锁定", "S3_LOCKED" => "三卖锁定",
        _ if crate::scanner_editor::CHAN_LINES.contains(&key) => crate::scanner_editor::chan_label(key),
        _ => key,
    }
}
pub(super) fn label<'a>(operand: &'a Value, labels: &'a Value) -> &'a str {
    let key = string(&operand["name"]);
    labels[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(key)
}
fn operand(o: &Value, labels: &Value) -> String {
    let mut out = String::new();
    if truth(&o["offset"]) {
        let _ = write!(out, "{}根前的 ", text(&o["offset"]));
    }
    if o["name"] == "NUMBER" {
        out.push_str(
            &o["value"]
                .as_f64()
                .map_or_else(|| text(&o["value"]), |n| number(n, -1)),
        );
    } else {
        let title = label(o, labels).split(" · ").next().unwrap_or_default();
        let _ = write!(out, "{title} · {}", line(string(&o["line"])));
    }
    if let Some(scale) = o["scale"].as_f64().filter(|s| *s != 0. && *s != 1.) {
        let _ = write!(out, " × {}", number(scale, -1));
    }
    out
}
fn six(r: &Value) -> bool {
    let left = &r["left"];
    let right = &r["right"];
    left["name"] == "SIXPULSE"
        && matches!(string(&left["line"]), "REDS" | "GREENS")
        && !truth(&left["offset"])
        && left["scale"].as_f64().unwrap_or(1.) == 1.
        && right["name"] == "NUMBER"
        && right["scale"].as_f64().unwrap_or(1.) == 1.
}
pub(super) fn summary(d: &Value) -> String {
    let r = &d["rule"];
    let mut out = String::new();
    if let Some(p) = r["period"].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(out, "{} · ", period(p));
    }
    match r["offset"].as_i64().unwrap_or(0) {
        0 => out.push_str("当前："),
        1 => out.push_str("上一根："),
        n => {
            let _ = write!(out, "{n}根前：");
        }
    }
    let op = string(&r["op"]);
    if six(r)
        && r["left"]["line"] == "REDS"
        && r["right"]["value"] == 6
        && !truth(&r["right"]["offset"])
        && matches!(op, "eq" | "reach")
    {
        out.push_str(if op == "reach" {
            "刚变六红"
        } else {
            "六红"
        });
    } else {
        let _ = write!(
            out,
            "{} {} {}",
            operand(&r["left"], &d["labels"]),
            d["operator"].as_str().unwrap_or(op),
            operand(&r["right"], &d["labels"])
        );
    }
    let min = r["min_count"].as_u64().unwrap_or(1);
    let max = r["max_count"].as_u64();
    let window = r["window"].as_u64().unwrap_or(1);
    let range = match max {
        Some(n) if n == min => format!("恰好 {min}"),
        Some(n) => format!("{min}–{n}"),
        None => format!("至少 {min}"),
    };
    let _ = match string(&r["temporal"]) {
        "streak" if max.is_none() => write!(out, "，已连续至少 {min} 根"),
        "streak" if max == Some(min) => write!(out, "，连续第 {min} 根"),
        "streak" => write!(out, "，连续第 {range} 根"),
        "all" => write!(out, "，最近 {window} 根每根满足"),
        "any" => write!(out, "，最近 {window} 根至少一次"),
        "count" => write!(out, "，最近 {window} 根满足 {range} 次"),
        _ => Ok(()),
    };
    out
}

pub(super) fn hint(r: &Value) -> String {
    let op = string(&r["op"]);
    let mut out = match op {
        "rise_eq" => "前一根 < 阈值，本根 = 阈值；阈值为 3 时，仅从下方升到 3，2→4 不算。",
        "fall_eq" => "前一根 > 阈值，本根 = 阈值；阈值为 3 时，仅从上方降到 3，4→2 不算。",
        "cross_above" => "前一根 ≤ 阈值，本根 > 阈值；2→3 不算超过 3，3→4 才算。",
        "cross_below" => "前一根 ≥ 阈值，本根 < 阈值；4→3 不算小于 3，3→2 才算。",
        "reach" => "前一根 < 阈值，本根 ≥ 阈值；阈值为 3 时，2→3、2→4 都算。",
        "fall" => "前一根 > 阈值，本根 ≤ 阈值；阈值为 3 时，4→3、4→2 都算。",
        "enter_eq" => "前一根 ≠ 阈值，本根 = 阈值；阈值为 3 时，2→3、4→3 算，3→3 不算。",
        "eq" => "只判断相等，可持续满足，不要求刚发生变化。",
        "lt" => "只判断当前小于，可持续满足，不要求刚发生变化。",
        "lte" => "只判断当前小于等于，可持续满足，不要求刚发生变化。",
        "gt" => "只判断当前大于，可持续满足，不要求刚发生变化。",
        "gte" => "只判断当前大于等于，可持续满足，不要求刚发生变化。",
        _ => "",
    }
    .to_owned();
    if six(r) && matches!(op, "lt" | "lte" | "eq" | "gt" | "gte") {
        let threshold = r["right"]["value"].as_f64().unwrap_or(f64::NAN);
        let numbers = (0..=6)
            .filter(|&n| {
                let value = n as f64;
                match op {
                    "lt" => value < threshold,
                    "lte" => value <= threshold,
                    "eq" => value == threshold,
                    "gt" => value > threshold,
                    _ => value >= threshold,
                }
            })
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("、");
        let _ = write!(
            out,
            " 当前允许的{}：{}。",
            line(string(&r["left"]["line"])),
            if numbers.is_empty() { "无" } else { &numbers }
        );
    }
    out
}

fn point(value: &Value) -> String {
    let Some(n) = value.as_f64() else {
        return "—".into();
    };
    let fixed = number(n, 3);
    number(fixed.parse().unwrap_or(n), -1)
}
pub(super) fn check(d: &Value) -> String {
    let r = &d["rule"];
    let c = &d["check"];
    let i = d["index"].as_u64().unwrap_or_default() + 1;
    let x = point(&c["left"]);
    let y = point(&c["right"]);
    if r.is_null() {
        return format!("{i}: {x} / {y}");
    }
    let op = string(&r["op"]);
    let symbol = match op {
        "gt" | "cross_above" => ">",
        "lt" | "cross_below" => "<",
        "gte" | "reach" => "≥",
        "lte" | "fall" => "≤",
        "enter_eq" | "rise_eq" | "fall_eq" | "eq" => "=",
        _ => op,
    };
    let name = if truth(&r["name"]) {
        text(&r["name"])
    } else {
        format!("条件 {i}")
    };
    let mut out = format!(
        "{name}：{} {x} {symbol} ",
        operand(&r["left"], &d["labels"])
    );
    if r["right"]["name"] != "NUMBER" {
        let _ = write!(out, "{} ", operand(&r["right"], &d["labels"]));
    }
    out.push_str(&y);
    if matches!(
        op,
        "cross_above" | "cross_below" | "reach" | "fall" | "enter_eq" | "rise_eq" | "fall_eq"
    ) {
        let _ = write!(
            out,
            "；前一根 {}（比较值 {}）",
            point(&c["previous_left"]),
            point(&c["previous_right"])
        );
    }
    out.push_str(if truth(&c["ok"]) {
        "；满足"
    } else {
        "；不满足"
    });
    if truth(&c["left_time"]) {
        let _ = write!(out, "；取值 {}", text(&d["time"]));
    }
    if let Some(streak) = c.get("streak") {
        let _ = write!(
            out,
            "；连续{}{}根",
            if truth(&c["streak_exact"]) {
                ""
            } else {
                "至少"
            },
            text(streak)
        );
    }
    if let Some(count) = c.get("count") {
        let _ = write!(out, "；{}根中{}次", text(&c["window"]), text(count));
    }
    out
}
