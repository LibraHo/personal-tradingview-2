//! Validate the whole pasted draft before modifying the visible plan.
use crate::{ledger_instrument, plan_autofill::merge, plan_draft::plan_anchors};
use serde_json::{json, Value};

type Check<T> = Result<T, &'static str>;

pub(super) fn symbol(value: &Value, market: &str) -> Check<String> {
    let mut code = value
        .as_str()
        .unwrap_or_default()
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .to_uppercase();
    if market == "CN" {
        if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
            let venue = match code.as_bytes() {
                [b'4' | b'8', ..] | [b'9', b'2', ..] => "BJ",
                [b'5' | b'6' | b'9', ..] => "SH",
                _ => "SZ",
            };
            code = format!("{venue}.{code}");
        }
    } else if !code.starts_with("US.") {
        code.insert_str(0, "US.");
    }
    if ledger_instrument::symbol(&code, market) {
        Ok(code)
    } else if market == "CN" {
        Err("请输入六位股票代码或带交易所的代码，例如 SH.510050。")
    } else {
        Err("请输入美股标的代码，例如 US.AAPL。")
    }
}

fn check_item(item: &Value, input: &Value) -> Check<()> {
    let source = item["source"].as_str().unwrap_or("");
    let params = &item["params"];
    if input["sources"].get(source).is_none()
        || input["periods"]
            .get(item["period"].as_str().unwrap_or(""))
            .is_none()
        || !params.is_object()
    {
        return Err("草稿的指标或周期无效。");
    }
    let n = |k: &str| params[k].as_f64().unwrap_or(f64::NAN);
    if source == "TREND"
        && !plan_anchors(
            params.as_object().unwrap().len(),
            n("time1"),
            n("price1"),
            n("time2"),
            n("price2"),
        )
    {
        return Err("趋势线需要两个不同时间的有效价格锚点。");
    }
    let signal = item["signal"].as_str().unwrap_or("");
    let threshold = item["threshold"].as_f64().unwrap_or(f64::NAN);
    if source=="CHANLUN" {
        return if matches!(signal,"B1"|"B2"|"B2S"|"B3"|"S1"|"S2"|"S2S"|"S3")
            && item["line"]=="main" && params.as_object().is_some_and(|p| p.is_empty())
            && matches!(item["confirmation"].as_str(),Some("close"|"live")) && threshold.is_finite() {
            Ok(())
        } else { Err("缠论信号格式无效。") };
    }
    if !matches!(
        signal,
        "reds" | "greens" | "above" | "below" | "bullish" | "bearish"
    ) || !threshold.is_finite()
        || !matches!(
            item["line"].as_str(),
            Some("main" | "upper" | "mid" | "lower")
        )
        || !matches!(item["confirmation"].as_str(), Some("close" | "live"))
    {
        return Err("草稿的指标条件格式不正确。");
    }
    if source == "BBI"
        && !params["periods"].as_array().is_some_and(|values| {
            values
                .iter()
                .all(|v| v.as_f64().is_some_and(|n| n > 0. && n.fract() == 0.))
        })
    {
        return Err("BBI 周期格式不正确。");
    }
    let valid = match source {
        "SIXPULSE" => {
            matches!(signal, "reds" | "greens")
                && threshold.fract() == 0.
                && (1.0..=6.0).contains(&threshold)
        }
        "MACD" => matches!(signal, "bullish" | "bearish"),
        _ => matches!(signal, "above" | "below"),
    };
    if !valid {
        return Err("草稿的指标与判断方式不匹配。");
    }
    Ok(())
}

fn price(value: &Value) -> bool {
    value.is_null() || value.as_f64().is_some_and(|n| n > 0. && n.is_finite())
}

fn import(input: &Value, market: &str) -> Check<Value> {
    let raw = &input["value"];
    if raw.get("symbol").is_some_and(|s| !s.is_null() && s != "")
        && symbol(&raw["symbol"], market)? != symbol(&input["symbol"], market)?
    {
        return Err("草稿标的与当前计划不同，请先核对。");
    }
    let value = raw.get("details").filter(|d| !d.is_null()).unwrap_or(raw);
    if value["version"] != 1 {
        return Err("请粘贴包含 version 为 1 的 details 草稿。");
    }
    let old = &input["details"];
    let mut details = input["defaults"].clone();
    for k in ["entry", "exit"] {
        details[k] = old[k].clone();
    }
    details = merge(&details, value);
    details["risk"] = merge(&old["risk"], &value["risk"]);
    details["risk"]["defense_reference"] = old["risk"]["defense_reference"].clone();
    details["levels"] = merge(
        &merge(&input["defaults"]["levels"], &old["levels"]),
        &value["levels"],
    );
    details["author"] = json!("agent");
    let strategy = old["strategy"].as_str().unwrap_or("indicator");
    details["strategy"] = json!(strategy);
    details["structure_mode"] = json!(old["structure_mode"].as_str().unwrap_or("manual"));
    details["tracking_period"] = old["tracking_period"].clone();
    let has = |k: &str| {
        details[k]["items"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    };
    if strategy == "limit_up" && (has("entry") || has("exit")) {
        return Err("打板计划请使用文字条件，清空指标列表。");
    }
    if strategy != "indicator" && has("entry") {
        return Err("当前入场方式使用文字触发条件，请清空入场指标列表。");
    }
    for k in ["entry", "exit"] {
        let g = &details[k];
        let items = g["items"]
            .as_array()
            .filter(|list| list.len() <= 12 && matches!(g["join"].as_str(), Some("any" | "all")))
            .ok_or("草稿的条件列表格式不正确。")?;
        for item in items {
            check_item(item, input)?;
        }
    }
    if ["title", "entry_note", "exit_note", "notes"]
        .iter()
        .any(|k| !details[*k].is_string())
    {
        return Err("草稿的文字字段格式不正确。");
    }
    let risk = &details["risk"];
    if !risk["note"].is_string()
        || !risk["defense_source"].is_string()
        || !matches!(
            details["mode"].as_str(),
            Some("regular" | "extended" | "all")
        )
        || !details["references"].is_array()
    {
        return Err("草稿的风险说明或行情时段无效。");
    }
    for key in ["entry_price", "qty", "budget", "max_position_percent"] {
        if !risk.get(key).is_some_and(price) {
            return Err("草稿的风险数值无效。");
        }
    }
    if risk["max_position_percent"]
        .as_f64()
        .is_some_and(|v| v > 100.)
    {
        return Err("仓位上限不能超过 100%。");
    }
    let levels = &details["levels"];
    if levels
        .as_object()
        .is_some_and(|o| o.values().any(|v| !price(v)))
    {
        return Err("草稿的关键价位无效。");
    }
    if let (Some(high), Some(low)) = (
        levels["platform_high"].as_f64(),
        levels["platform_low"].as_f64(),
    ) {
        if high < low {
            return Err("前期平台上沿不能低于下沿。");
        }
    }
    let mut patch = json!({"details":details});
    if let Some(stop) = raw.get("stop") {
        if !price(stop) {
            return Err("草稿的防守价无效。");
        }
        patch["stop"] = stop.clone();
    }
    if raw["size"].is_string() {
        patch["size"] = raw["size"].clone();
    }
    Ok(json!({"patch":patch}))
}

pub fn dispatch(action: &str, input: &Value) -> Value {
    let market = input["market"].as_str().unwrap_or("");
    let result = match action {
        "symbol" => symbol(&input["raw"], market).map(|v| json!({"code":v})),
        _ => import(input, market),
    };
    result.unwrap_or_else(|error| json!({"error":error}))
}
