//! Strategy drafts and client eligibility. The trading service independently
//! validates every arm request and owns the actual authorization lifetime.
use crate::scan_panel::{items, string};
use serde_json::{json, Value};
const PERIODS: [&str; 5] = ["1m", "5m", "15m", "30m", "60m"];
const NAMES: [&str; 11] = [
    "VWAP", "BBI", "EMA", "SMA", "MACD", "RSI", "BOLL", "ATR", "DMI", "VOLUME", "PYTHON",
];
const MAX: usize = 8;
const BBI: [u8; 4] = [3, 6, 12, 24];

fn lines(name: &str) -> &'static [&'static str] {
    match name {
        "VWAP" | "BBI" | "EMA" | "SMA" | "RSI" => &["main"],
        "MACD" => &["macd", "signal", "hist"],
        "BOLL" => &["mid", "upper", "lower"],
        "ATR" => &["main", "stop_long", "stop_short"],
        "DMI" => &["plus_di", "minus_di", "adx"],
        "VOLUME" => &["volume", "average"],
        _ => &[],
    }
}

fn catalog() -> Value {
    let outputs: Value = NAMES
        .iter()
        .map(|&n| (n.to_owned(), json!(lines(n))))
        .collect();
    json!({"periods":PERIODS,"names":NAMES,"lines":outputs,"maximum":MAX,"bbi":BBI,
 "operators":[["cross_above","上穿"],["cross_below","下穿"],["gt","大于"],["gte","大于等于"],["lt","小于"],["lte","小于等于"],["eq","等于"]],
 "condition":{"left":"close","op":"gt","right":0},
 "protection":{"name":"策略成交后止损","percent":2.5,"mode":"STOP","tolerance":0}})
}

fn initial(d: &Value) -> Value {
    let period = string(&d["period"]);
    let rule = |op: &str| json!({"join":"all","conditions":[{"left":"vwap:main","op":op,"right":"bbi:main"}]});
    json!({"name":"我的指标策略","symbol":d["symbol"],"period":if PERIODS.contains(&period){period}else{"60m"},
 "mode":d["mode"],"cross_session":false,
 "sources":[{"id":"vwap","name":"VWAP","params":{"reset":"session"}},{"id":"bbi","name":"BBI","params":{"periods":BBI}}],
 "buy":rule("cross_above"),"sell":rule("cross_below"),
 "execution":{"qty":10,"sell_percent":100,"session":"RTH","offset_percent":0.1,"max_deviation":1,"flat_only":true,"max_executions":1}})
}

fn import(d: &Value) -> Value {
    // The host parses only selected parameter strings, retaining the user's key order.
    let sources = items(&d["rows"])
        .iter()
        .enumerate()
        .filter(|(_, row)| NAMES.contains(&string(&row["name"])))
        .take(MAX)
        .enumerate()
        .map(|(n, (index, row))| {
            let title = row["title"]
                .as_str()
                .filter(|v| !v.is_empty())
                .unwrap_or(string(&row["name"]));
            json!({"index":index,"id":format!("chart{n}"),"name":row["name"],"title":title})
        })
        .collect::<Vec<_>>();
    if sources.is_empty() {
        return json!({"error":"当前图表没有可引用的内置或 Python 指标"});
    }
    let empty = json!({"join":"all","conditions":[]});
    json!({"sources":sources,"buy":empty,"sell":empty})
}

fn python_labels(code: &str) -> Vec<&str> {
    // Mirror the original quoted-key suggestions without executing user code.
    let mut labels = Vec::new();
    let mut start = None;
    for (i, c) in code.char_indices() {
        if !matches!(c, '"' | '\'') {
            continue;
        }
        if let Some(begin) = start {
            if begin < i && code[i + 1..].trim_start().starts_with(':') {
                labels.push(&code[begin..i]);
                start = None;
                continue;
            }
        }
        start = Some(i + 1);
    }
    if labels.is_empty() {
        labels.push("main")
    }
    labels
}

fn options(d: &Value) -> Value {
    let mut out = [
        ("close", "收盘价"),
        ("open", "开盘价"),
        ("high", "最高价"),
        ("low", "最低价"),
        ("volume", "成交量"),
    ]
    .map(|(v, l)| json!({"value":v,"label":l}))
    .to_vec();
    for row in items(&d["sources"]) {
        let name = string(&row["name"]);
        let title = row["title"]
            .as_str()
            .filter(|t| !t.is_empty())
            .unwrap_or(name);
        let id = string(&row["id"]);
        let labels = match lines(name) {
            [] => python_labels(string(&row["code"])),
            fixed => fixed.to_vec(),
        };
        for line in labels {
            out.push(json!({"value":format!("{id}:{line}"),"label":format!("{title} · {line}")}));
        }
    }
    for line in items(&d["series"]) {
        if !out.iter().any(|o| o["value"] == *line) {
            out.push(json!({"value":line,"label":line}))
        }
    }
    Value::Array(out)
}

fn arm(d: &Value) -> Value {
    let acc = string(&d["acc"]);
    let env = items(&d["accounts"])
        .iter()
        .find(|a| a["acc_id"] == acc)
        .map(|a| string(&a["trd_env"]))
        .unwrap_or_default();
    let unlock = &d["unlock"];
    let live = env == "REAL"
        && unlock["acc_id"] == acc
        && unlock["expires"]
            .as_f64()
            .zip(d["now"].as_f64())
            .is_some_and(|(expiry, now)| expiry > now);
    let ok = !acc.is_empty()
        && (env == "SIMULATE" || live)
        && d["confirmed"] == true
        && d["busy"] == false
        && d["id"].is_string();
    let request = ok.then(|| json!({"id":d["id"],"acc_id":acc,"env":env,"confirm":"ARM STRATEGY"}));
    json!({"locked":env=="REAL"&&!live,"request":request})
}

pub(super) fn view(d: &Value) -> Value {
    match string(&d["op"]) {
        "catalog" => catalog(),
        "initial" => initial(d),
        "import" => import(d),
        "options" => options(d),
        "arm" => arm(d),
        "source" => {
            let params = if d["name"] == "PYTHON" {
                json!({"code":"fast = EMA(C, PARAMS[\"fast\"])\nslow = EMA(C, PARAMS[\"slow\"])\nresult = {\"差值\": fast - slow}","inputs":{"fast":12,"slow":26}})
            } else {
                json!({})
            };
            json!({"id":d["id"],"name":d["name"],"params":params})
        }
        _ => Value::Null,
    }
}
