//! Normalize persisted trading-plan models, including defaults introduced after V1.
use serde_json::{json, Map, Value};
use std::collections::HashSet;

type Object = Map<String, Value>;
const PERIODS: &[&str] = &[
    "1m", "5m", "15m", "30m", "60m", "120m", "240m", "1d", "1w", "1mo",
];
fn shape(source: &Object, defaults: Value) -> Option<Object> {
    let mut out = defaults.as_object()?.clone();
    if source.keys().any(|k| !out.contains_key(k)) {
        return None;
    }
    out.extend(source.clone());
    Some(out)
}
fn text(out: &mut Object, key: &str, min: usize, max: usize) -> Option<()> {
    let value = out[key].as_str()?.trim();
    if !(min..=max).contains(&value.chars().count()) {
        return None;
    }
    out.insert(key.into(), Value::from(value.to_owned()));
    Some(())
}
fn choice(value: &Value, allowed: &[&str]) -> Option<()> {
    allowed.contains(&value.as_str()?).then_some(())
}
fn numeric(out: &mut Object, key: &str, nullable: bool) -> Option<()> {
    if nullable && out[key].is_null() {
        return Some(());
    }
    let n = out[key].as_f64().filter(|v| v.is_finite() && *v > 0.)?;
    out.insert(key.into(), json!(n));
    Some(())
}
fn valid_int(v: &Value, max: i64) -> bool {
    v.as_i64().is_some_and(|n| n > 0 && n <= max)
}

fn condition(v: &Value) -> Option<Value> {
    let source = v.as_object()?;
    let mut out = shape(
        source,
        json!({"id":null,"source":null,"period":null,"signal":null,"line":"main","threshold":6,"params":{},"confirmation":"close"}),
    )?;
    text(&mut out, "id", 1, 128)?;
    choice(&out["period"], PERIODS)?;
    choice(&out["line"], &["main", "upper", "mid", "lower"])?;
    choice(&out["confirmation"], &["close", "live"])?;
    let threshold = out["threshold"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.)?;
    if source.contains_key("threshold") {
        out.insert("threshold".into(), json!(threshold));
    }
    let kind = out["source"].as_str()?;
    let params = out["params"].as_object()?;
    if kind == "TREND" {
        choice(&out["signal"], &["above", "below"])?;
        if out["line"] != "main"
            || params.len() != 4
            || !["time1", "time2"].iter().all(|k| {
                params
                    .get(*k)
                    .is_some_and(|v| valid_int(v, 8_640_000_000_000))
            })
            || params["time1"].as_i64()? >= params["time2"].as_i64()?
            || !["price1", "price2"].iter().all(|k| {
                params
                    .get(*k)
                    .and_then(Value::as_f64)
                    .is_some_and(|n| n.is_finite() && n > 0.)
            })
        {
            return None;
        }
        return Some(Value::Object(out));
    }
    use nas_market_storage::plan_conditions::{self, DefaultParam};
    let mut defaults = Object::new();
    for (key, value) in plan_conditions::defaults(kind)? {
        defaults.insert(
            (*key).into(),
            match value {
                DefaultParam::Number(n) => json!(n),
                DefaultParam::Periods => json!(plan_conditions::BBI_PERIODS),
                DefaultParam::Session => json!("session"),
            },
        );
    }
    if plan_conditions::signal_error(
        kind,
        out["signal"].as_str()?,
        out["line"].as_str()?,
        threshold,
        false,
    )
    .is_some()
    {
        return None;
    }
    let mut normalized = shape(params, Value::Object(defaults))?;
    for (key, value) in &mut normalized {
        match key.as_str() {
            "reset" => choice(value, &["session", "day", "never"])?,
            "periods" => {
                value.as_array().filter(|vs| {
                    (1..=12).contains(&vs.len()) && vs.iter().all(|v| valid_int(v, 2000))
                })?;
            }
            _ => {
                let n = value
                    .as_f64()
                    .filter(|n| *n > 0. && *n <= 2000. && (key == "stddev" || n.fract() == 0.))?;
                if kind == "SIXPULSE" {
                    *value = json!(n as i32)
                }
            }
        }
    }
    if normalized.contains_key("fast")
        && normalized["fast"].as_f64()? >= normalized["slow"].as_f64()?
    {
        return None;
    }
    if kind == "SIXPULSE"
        && (normalized["rsiFast"].as_i64()? >= normalized["rsiSlow"].as_i64()?
            || normalized["mtmFast"].as_i64()? >= normalized["mtmSlow"].as_i64()?)
    {
        return None;
    }
    out.insert("params".into(), Value::Object(normalized));
    Some(Value::Object(out))
}
fn details(source: &Object) -> Option<Value> {
    let mut out = shape(
        source,
        json!({"tracking_period":null,"strategy":"indicator","structure_mode":"manual","version":1,"title":"","entry":{},"exit":{},
        "entry_note":"","exit_note":"","notes":"","risk":{},"levels":{},"mode":"regular","references":[],"author":"manual"}),
    )?;
    if out["version"].as_i64() != Some(1) {
        return None;
    }
    if !out["tracking_period"].is_null() {
        choice(&out["tracking_period"], PERIODS)?
    }
    choice(
        &out["strategy"],
        &["indicator", "limit_up", "news", "other"],
    )?;
    choice(&out["structure_mode"], &["manual", "auto"])?;
    choice(&out["mode"], &["regular", "extended", "all"])?;
    choice(&out["author"], &["manual", "agent"])?;
    text(&mut out, "title", 0, 100)?;
    for k in ["entry_note", "exit_note", "notes"] {
        text(&mut out, k, 0, 5000)?
    }
    let mut ids = HashSet::new();
    for key in ["entry", "exit"] {
        let mut group = shape(out[key].as_object()?, json!({"join":"all","items":[]}))?;
        choice(&group["join"], &["all", "any"])?;
        let items = group["items"].as_array().filter(|v| v.len() <= 12)?;
        if !items.is_empty()
            && (out["strategy"] == "limit_up" || key == "entry" && out["strategy"] != "indicator")
        {
            return None;
        }
        let items = items.iter().map(condition).collect::<Option<Vec<_>>>()?;
        for item in &items {
            if !ids.insert(item["id"].as_str()?.to_owned()) {
                return None;
            }
        }
        group.insert("items".into(), Value::Array(items));
        out.insert(key.into(), Value::Object(group));
    }
    let previous = out["risk"].as_object()?;
    let mut risk = shape(
        previous,
        json!({"defense_reference":null,"entry_price":null,"qty":null,"budget":null,"max_position_percent":null,"defense_source":"手动填写","note":""}),
    )?;
    if !risk["defense_reference"].is_null() {
        if out["strategy"] == "limit_up" {
            return None;
        }
        let mut defense = shape(
            risk["defense_reference"].as_object()?,
            json!({"condition":null,"period":null,"label":null}),
        )?;
        choice(&defense["period"], PERIODS)?;
        text(&mut defense, "label", 1, 160)?;
        if !defense["condition"].is_null() {
            let c = condition(&defense["condition"])?;
            defense.insert("condition".into(), c);
        }
        risk.insert("defense_reference".into(), Value::Object(defense));
    }
    if !previous.contains_key("defense_reference") {
        risk.remove("defense_reference");
    }
    for k in ["entry_price", "qty", "budget", "max_position_percent"] {
        numeric(&mut risk, k, true)?
    }
    if risk["max_position_percent"]
        .as_f64()
        .is_some_and(|n| n > 100.)
    {
        return None;
    }
    text(&mut risk, "defense_source", 0, 200)?;
    text(&mut risk, "note", 0, 5000)?;
    out.insert("risk".into(), Value::Object(risk));
    let mut levels = shape(
        out["levels"].as_object()?,
        json!({"previous_high":null,"previous_low":null,"platform_high":null,"platform_low":null,"gap_up":null,"gap_down":null,"take_profit":null}),
    )?;
    for k in [
        "previous_high",
        "previous_low",
        "platform_high",
        "platform_low",
        "gap_up",
        "gap_down",
        "take_profit",
    ] {
        numeric(&mut levels, k, true)?
    }
    if levels["platform_high"]
        .as_f64()
        .zip(levels["platform_low"].as_f64())
        .is_some_and(|(a, b)| a < b)
    {
        return None;
    }
    out.insert("levels".into(), Value::Object(levels));
    let mut refs = Vec::new();
    for item in out["references"].as_array().filter(|v| v.len() <= 30)? {
        let mut r = shape(
            item.as_object()?,
            json!({"label":null,"price":null,"period":null,"bar_time":null}),
        )?;
        text(&mut r, "label", 1, 160)?;
        numeric(&mut r, "price", false)?;
        choice(&r["period"], PERIODS)?;
        r["bar_time"].as_u64()?;
        refs.push(Value::Object(r))
    }
    out.insert("references".into(), Value::Array(refs));
    // Omission and explicit null have different historical request fingerprints.
    for key in ["strategy", "structure_mode", "tracking_period"] {
        if !source.contains_key(key) {
            out.remove(key);
        }
    }
    Some(Value::Object(out))
}

pub fn fields(input: &Object) -> Option<Value> {
    let mut out = shape(
        input,
        json!({"symbol":null,"period":null,"side":null,"trigger":null,"size":"","stop":null,"status":"active","details":null,"reflection":null}),
    )?;
    if out["reflection"].is_null() {
        out.remove("reflection");
    } else {
        if out["status"] != "closed" {
            return None;
        }
        let mut review = shape(
            out["reflection"].as_object()?,
            json!({"why":null,"outcome":null,"next_step":null}),
        )?;
        for name in ["why", "outcome", "next_step"] {
            text(&mut review, name, 1, 2000)?;
        }
        out.insert("reflection".into(), Value::Object(review));
    }
    text(&mut out, "symbol", 1, 128)?;
    choice(&out["period"], PERIODS)?;
    choice(&out["side"], &["BUY", "SELL"])?;
    text(&mut out, "trigger", 1, 2000)?;
    text(&mut out, "size", 0, 2000)?;
    numeric(&mut out, "stop", true)?;
    choice(&out["status"], &["draft", "active", "closed", "skipped"])?;
    if !input.contains_key("details") {
        out.remove("details");
    } else if !out["details"].is_null() {
        let value = details(out["details"].as_object()?)?;
        out.insert("details".into(), value);
    }
    Some(Value::Object(out))
}

/// Normalize the unsaved editor form separately from a persisted plan.
pub fn autofill(input: &Object) -> Option<Value> {
    let mut out = shape(
        input,
        json!({
            "request_id":null,"symbol":null,"period":null,"side":null,
            "details":null,"size":"","stop":null,"last_close":null
        }),
    )?;
    if input.contains_key("request_id") {
        text(&mut out, "request_id", 32, 32)?;
        if !out["request_id"]
            .as_str()?
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return None;
        }
    } else {
        out.insert(
            "request_id".into(),
            json!(nas_market_trading::uuid_hex().ok()?),
        );
    }
    text(&mut out, "symbol", 0, 32)?;
    choice(&out["period"], PERIODS)?;
    choice(&out["side"], &["BUY", "SELL"])?;
    text(&mut out, "size", 0, 2000)?;
    numeric(&mut out, "stop", true)?;
    numeric(&mut out, "last_close", true)?;
    let mut normalized = details(out["details"].as_object()?)?;
    // Saved plans preserve omitted defaults for their digest. A live form needs the effective strategy.
    if normalized.get("strategy").is_none() {
        normalized["strategy"] = json!("indicator");
    }
    out.insert("details".into(), normalized);
    Some(Value::Object(out))
}
