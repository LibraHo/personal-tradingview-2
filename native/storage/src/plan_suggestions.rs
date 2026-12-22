//! Suggest fields for a validated draft. Used by the HTTP listener and the OpenClaw adapter.
use indexmap::IndexMap;
use serde_json::{json, Value};

// Python's default :g uses six significant digits and switches notation after rounding.
fn label(value: f64) -> String {
    let scientific = format!("{value:.5e}");
    let Some((mantissa, power)) = scientific.split_once('e') else {
        return scientific;
    };
    let exponent = power.parse::<i32>().unwrap_or_default();
    let digits = mantissa.trim_end_matches('0').trim_end_matches('.');
    if !(-4..6).contains(&exponent) {
        return format!("{digits}e{exponent:+03}");
    }
    let places = (5 - exponent) as usize;
    let fixed = format!("{value:.places$}");
    if places == 0 {
        fixed
    } else {
        fixed.trim_end_matches('0').trim_end_matches('.').into()
    }
}

fn summary(group: &Value) -> Option<String> {
    let mut labels = Vec::new();
    for item in group["items"].as_array()? {
        let source = item["source"].as_str()?;
        let period = item["period"].as_str()?;
        let signal = item["signal"].as_str()?;
        let above = signal == "above";
        if source == "TREND" {
            let params = &item["params"];
            labels.push(format!(
                "{} {}（{} → {}）",
                period,
                if above {
                    "突破趋势线"
                } else {
                    "跌破趋势线"
                },
                label(params["price1"].as_f64()?),
                label(params["price2"].as_f64()?)
            ));
            continue;
        }
        let text = match source {
            "CHANLUN" => match signal.strip_suffix("_LOCKED") {
                Some(code) => format!("{code} 收盘锁定"),
                None => format!("{signal} 结构候选"),
            },
            "SIXPULSE" => format!(
                "至少 {} {}",
                label(item["threshold"].as_f64()?),
                if signal == "reds" { "红" } else { "绿" }
            ),
            "MACD" => {
                if signal == "bullish" {
                    "DIF ≥ DEA".into()
                } else {
                    "DIF ≤ DEA".into()
                }
            }
            "PRICE" | "RSI" => format!(
                "{} {}",
                if above { "≥" } else { "≤" },
                label(item["threshold"].as_f64()?)
            ),
            _ => {
                let line = match item["line"].as_str()? {
                    "upper" => "上轨",
                    "lower" => "下轨",
                    "mid" => "中轨",
                    _ => "该线",
                };
                format!(
                    "{}{line}",
                    if above {
                        "价格站上"
                    } else {
                        "价格跌破"
                    }
                )
            }
        };
        let name = match source {
            "SIXPULSE" => "六脉",
            "PRICE" => "价格",
            "CHANLUN" => "缠论",
            other => other,
        };
        labels.push(format!("{period} {name} {text}"));
    }

    Some(labels.join(if group["join"] == "all" {
        "，且"
    } else {
        "，或"
    }))
}

fn settlement(market: &str, symbol: &str) -> &'static str {
    if market != "CN" {
        return "";
    }
    // The ledger has already accepted the exchange and six ASCII digits.
    if ["SH.60", "SH.68", "SZ.00", "SZ.30", "BJ."]
        .iter()
        .any(|prefix| symbol.starts_with(prefix))
    {
        "普通 A 股实行 T+1。当日买入的股票最早下一交易日可卖；盘中退出仅适用于已有可卖数量。"
    } else {
        "请核对该品种的回转交易规则及已有可卖数量。普通 A 股当日新买股份最早下一交易日可卖，部分 ETF 支持当日回转。"
    }
}

pub struct Suggestion {
    pub fields: IndexMap<String, Value>,
    pub entry: Option<f64>,
    pub stop: Option<f64>,
    pub target: Option<f64>,
    pub settlement: &'static str,
}

pub fn blanks(body: &Value) -> Vec<String> {
    let d = &body["details"];
    [
        ("title", &d["title"]),
        ("entry_note", &d["entry_note"]),
        ("exit_note", &d["exit_note"]),
        ("risk_note", &d["risk"]["note"]),
    ]
    .into_iter()
    .filter(|(_, v)| v.as_str().is_none_or(|s| s.trim().is_empty()))
    .map(|(key, _)| key.to_string())
    .collect()
}

pub fn from_json(
    market: &str,
    body: &str,
    last_close: Option<f64>,
    blanks: Vec<String>,
    local: bool,
) -> Option<Suggestion> {
    suggest(
        market,
        &serde_json::from_str(body).ok()?,
        last_close,
        blanks,
        local,
    )
}

pub fn suggest(
    market: &str,
    body: &Value,
    last_close: Option<f64>,
    blanks: Vec<String>,
    local: bool,
) -> Option<Suggestion> {
    let details = &body["details"];
    let risk = &details["risk"];
    let levels = &details["levels"];
    let strategy = details["strategy"].as_str()?;
    let board = strategy == "limit_up";
    let symbol = body["symbol"].as_str()?;
    let mut fields = IndexMap::new();
    let mut entry = risk["entry_price"].as_f64();
    if !board && entry.is_none() {
        if let Some(last) = last_close {
            entry = Some(format!("{last:.8}").parse().ok()?);
            fields.insert("entry_price".into(), json!(entry));
        }
    }
    let mut stop = body["stop"].as_f64();
    let mut target = levels["take_profit"].as_f64();
    if let Some(price) = entry.filter(|p| !board && *p != 0.) {
        let buy = body["side"] == "BUY";
        let mut support: Option<(f64, &str, f64)> = None;
        let mut profit: Option<(f64, f64)> = None;
        for (key, name) in [
            ("previous_low", "前低"),
            ("platform_low", "平台下沿"),
            ("previous_high", "前高"),
            ("platform_high", "平台上沿"),
        ] {
            let Some(value) = levels[key].as_f64() else {
                continue;
            };
            let distance = (value - price).abs();
            if if buy { value < price } else { value > price } {
                let candidate = (distance, name, value);
                if support.is_none_or(|v| candidate < v) {
                    support = Some(candidate);
                }
            } else if value != price {
                let candidate = (distance, value);
                if profit.is_none_or(|v| candidate < v) {
                    profit = Some(candidate);
                }
            }
        }

        if stop.is_none() && risk["defense_reference"].is_null() {
            if let Some((_, name, price)) = support {
                stop = Some(price);
                fields.insert("stop".into(), json!(price));
                fields.insert("defense_source".into(), json!(format!("{name} · 固定价")));
            }
        }
        if target.is_none() {
            if let Some((_, price)) = profit {
                target = Some(price);
                fields.insert("take_profit".into(), json!(price));
            }
        }
    }
    if let Some(quantity) = risk["qty"]
        .as_f64()
        .filter(|_| body["size"].as_str().unwrap_or_default().is_empty())
    {
        fields.insert("size".into(), json!(format!("计划 {} 股", label(quantity))));
    }
    if local {
        for blank in blanks {
            let text = match blank.as_str() {
                "title" => format!(
                    "{symbol} · {} {}",
                    body["period"].as_str()?,
                    if board {
                        "打板计划"
                    } else {
                        "交易计划"
                    }
                ),
                "entry_note" => {
                    let group = &details["entry"];
                    let mut text = match strategy {
                        "news" => {
                            "核对消息来源、发布时间和公告原文，确认与标的相关后再评估入场。".into()
                        }
                        "other" => "待填写自定义触发条件及确认方式。".into(),
                        "limit_up" => "首封时核对封单和板块跟随；若已炸板，等回封再评估。".into(),
                        _ if !group["items"].as_array()?.is_empty() => {
                            format!("观察{}。", summary(group)?)
                        }
                        _ => "触发条件待确认，确认前保持观察。".into(),
                    };
                    if !board && entry.is_some_and(|n| n != 0.) {
                        text.push_str(&format!(" 入场参考 {}。", label(entry?)));
                    }
                    text
                }
                "exit_note" => {
                    let group = &details["exit"];
                    let mut text = if board {
                        "回封失败或封单持续减弱时放弃排板；已成交部分按可卖时段复核退出条件。"
                            .into()
                    } else if !group["items"].as_array()?.is_empty() {
                        format!("出现{}时复核退出安排。", summary(group)?)
                    } else {
                        "退出条件待确认。".into()
                    };
                    for (name, value) in [("防守", &stop), ("止盈", &target)] {
                        if !board && value.is_some_and(|n| n != 0.) {
                            text.push_str(&format!(" {name}参考 {}。", label((*value)?)));
                        }
                    }
                    text
                }
                "risk_note" => if board {
                    "记录开板次数、回封时间和次日流动性，排板时考虑无法成交或撤单的情况。"
                } else {
                    "留意跳空越过防守位的情况，成交价可能与计划点位有差异。"
                }
                .into(),
                _ => continue,
            };

            fields.insert(blank, json!(text));
        }
    }
    Some(Suggestion {
        fields,
        entry,
        stop,
        target,
        settlement: settlement(market, symbol),
    })
}

pub fn exit_note(note: &str, settlement: &str) -> Option<String> {
    if settlement.is_empty()
        || ["T+1", "下一交易日", "回转交易规则"]
            .iter()
            .any(|word| note.contains(word))
    {
        return None;
    }
    let prefix: String = note
        .chars()
        .take(4999usize.saturating_sub(settlement.chars().count()))
        .collect();
    Some(format!("{prefix} {settlement}"))
}
