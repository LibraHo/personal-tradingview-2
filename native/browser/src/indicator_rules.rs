//! Indicator applicability and moving-average line plans. Only distinct symbols
//! and periods cross this bridge. Numeric history stays in the indicator engine.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};

fn averages(d: &Value) -> Value {
    let prefix = if d["name"] == "EMA" { "EMA" } else { "MA" };
    if d.get("periods").is_none() && d["legacy"] == true {
        // Single-period settings predate named lines and accept JS numeric coercion.
        let n = &d["period"];
        let period = match n.as_str() {
            Some("Infinity") => n.clone(),
            Some("-Infinity") => json!(1),
            _ => json!(n.as_f64().filter(|v| *v != 0.0).unwrap_or(14.0).max(1.0)),
        };
        return json!({"lines":[["main",period]]});
    }
    let default = json!([5, 10, 20]);
    let periods = items(d.get("periods").unwrap_or(&default));
    let invalid = || json!({"error":"均线周期须为 1–2000 的整数，最多 12 条"});
    if !(1..=12).contains(&periods.len()) {
        return invalid();
    }
    let mut lines = Vec::new();
    for value in periods {
        let Some(period) = value.as_u64().filter(|v| (1..=2000).contains(v)) else {
            return invalid();
        };
        if !lines.iter().any(|&(_, n)| n == period) {
            lines.push((format!("{prefix}{period}"), period));
        }
    }
    json!({"lines":lines})
}

fn a_share(symbol: &str) -> bool {
    let bytes = symbol.as_bytes();
    bytes.len() == 9
        && (symbol.starts_with("SH.") || symbol.starts_with("SZ."))
        && matches!(bytes[3], b'0' | b'3' | b'6')
        && bytes[4..].iter().all(u8::is_ascii_digit)
}

fn scope(d: &Value) -> Value {
    let fulai = d["name"] == "FULAI";
    let graph = d["graph"] == true;
    let market = string(&d["market"]);
    let fixed = string(&d["fixed"]);
    let mut shares = Vec::new();
    let mut available = true;
    for row in items(&d["symbols"]) {
        let symbol = string(&row[0]);
        let stock = a_share(symbol);
        if stock {
            shares.push(symbol);
        }
        let applies = match symbol {
            _ if fulai => symbol == "CN" || stock,
            "" if graph => true,
            "CN" | "US" => market.is_empty() || market == symbol,
            _ => row[1] == true,
        };
        if fulai && graph && !applies {
            return json!({"error":"福来仅支持沪深A股"});
        }
        available &= applies;
    }
    if !fixed.is_empty() && items(&d["periods"]).iter().any(|p| p != fixed) {
        available = false;
    }
    json!({"available":available,"shares":shares})
}

// The formula editor uses JavaScript ASCII word boundaries. A variable
// such as VOL_1 or MYVOLUME does not make volume a required input.
fn formula_fields(source: &str) -> Value {
    let needs_volume = source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| {
            ["V", "VOL", "VOLUME"]
                .iter()
                .any(|v| word.eq_ignore_ascii_case(v))
        });
    if needs_volume {
        json!(["volume"])
    } else {
        json!([])
    }
}

// Counts are taken directly from the browser's numeric columns. Never
// serialize a whole price history just to report a missing input.
fn input_issue(d: &Value) -> String {
    let spec = &d["spec"];
    if let Some(allowed) = spec["providers"].as_array() {
        if items(&d["providers"])
            .iter()
            .any(|source| !allowed.contains(source))
        {
            let names = allowed.iter().map(string).collect::<Vec<_>>().join("、");
            return format!("需要行情源 {names}");
        }
    }
    let basis = string(&spec["adjustment"]);
    if !basis.is_empty()
        && items(&d["adjustments"])
            .iter()
            .any(|actual| actual != basis)
    {
        let label = match basis {
            "none" => "不复权",
            "qfq" => "前复权",
            "hfq" => "后复权",
            _ => "undefined",
        };
        return format!("需要{label}价格");
    }
    for row in items(&d["missing"]) {
        let count = row[1].as_u64().unwrap_or_default();
        if count == 0 {
            continue;
        }
        let label = match string(&row[0]) {
            "volume" => "成交量（股）",
            "turnover" => "成交额",
            "chip_winner_95" => "逐根历史 WINNER(0.95×收盘价)",
            "chip_cost_85" => "逐根历史 COST(85)",
            field => field,
        };
        return format!("所需的{label}缺失，影响 {count} 根 K 线");
    }
    String::new()
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "averages" => averages(d),
        "scope" => scope(d),
        "formula_fields" => formula_fields(string(&d["formula"])),
        "input_issue" => Value::String(input_issue(d)),
        "metadata" => json!({"labels":{"60m":"1小时","120m":"2小时","1d":"日线"},
            "resonance":["CHIEF_RESONANCE","CHIEF_RESONANCE_PANE"]}),
        _ => Value::Null,
    }
}
