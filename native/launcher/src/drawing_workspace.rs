//! Normalize browser workspace drawings while preserving unrelated market settings.
use crate::drawing_value::{Object, Value};
use crate::legacy_json::{self, Encoding};
use std::collections::HashSet;

pub const KINDS: [(&str, &str); 4] = [
    ("horizontal", "drawings"),
    ("trend", "trends"),
    ("fib", "fibos"),
    ("measure", "measures"),
];
type Rules<T> = Result<T, &'static str>;
const STYLE: &str = "画线颜色、粗细、线型或显隐格式不正确";
const POINTS: &str = "需要两个有效端点，价格须大于零，time 使用 Unix 秒";
const LEVELS: &str = "比例须为 0–4.236 的数值，最多 32 条";
const COLORS: &str = "比例颜色格式不正确";
pub fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"_.:-".contains(&v))
}
fn color(value: &Value) -> bool {
    value.text().is_some_and(|s| {
        s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    })
}
fn dict<const N: usize>(fields: [(&str, Value); N]) -> Object {
    fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}
fn points(raw: &Value, measure: bool) -> Rules<Vec<Value>> {
    let list = raw
        .field("points")
        .array()
        .filter(|v| v.len() == 2)
        .ok_or(POINTS)?;
    let mut out = Vec::new();
    for p in list {
        let time = p.field("time");
        let price = p.field("price");
        if !time.number().is_some_and(|n| n > 0. && n <= 4102444800.)
            || !price.number().is_some_and(|n| n > 0.)
        {
            return Err(POINTS);
        }
        out.push(Value::Object(dict([
            ("time", time.clone()),
            ("price", price.clone()),
        ])));
    }
    if !measure && out[0].field("time").equal(out[1].field("time")) {
        return Err("需要两个时间不同、价格大于零的端点，time 使用 Unix 秒");
    }
    Ok(out)
}

fn fib(raw: &Object, out: &mut Object, strict: bool) -> Rules<()> {
    if let Some(value) = raw.get("levels") {
        let values = value.array().filter(|v| v.len() <= 32).ok_or(LEVELS)?;
        let mut levels: Vec<Value> = Vec::new();
        for level in values {
            if !level.number().is_some_and(|n| (0.0..=4.236).contains(&n)) {
                return Err(LEVELS);
            }
            if !levels.iter().any(|v| v.equal(level)) {
                levels.push(level.clone());
            }
        }
        out.insert("levels".into(), Value::List(levels));
    }
    let mut colors = Object::new();
    if let Some(value) = raw.get("levelColors") {
        let values = value.map().filter(|v| v.len() <= 64).ok_or(COLORS)?;
        for (ratio, c) in values {
            let key: String = ratio
                .trim()
                .chars()
                .map(|c| {
                    crate::drawing_value::decimal_digit(c)
                        .and_then(|n| char::from_digit(n, 10))
                        .unwrap_or(c)
                })
                .collect();
            let valid_underscores = key.as_bytes().iter().enumerate().all(|(i, &v)| {
                v != b'_'
                    || i > 0
                        && key.as_bytes()[i - 1].is_ascii_digit()
                        && key.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit)
            });
            let parsed = key
                .replace('_', "")
                .parse::<f64>()
                .ok()
                .filter(|n| valid_underscores && (0.0..=4.236).contains(n));
            if let Some(n) = parsed.filter(|_| color(c)) {
                let key = if n.fract() == 0. {
                    (n as u32).to_string()
                } else {
                    legacy_json::float(n).ok_or(COLORS)?
                };
                colors.insert(key, c.clone());
            } else if strict {
                return Err(COLORS);
            }
        }
    }
    out.insert("levelColors".into(), Value::Object(colors));
    Ok(())
}
pub fn clean(raw: &Value, kind: &str, id: &str, strict: bool) -> Rules<Value> {
    let (default_color, extras): (&str, &[&str]) = match kind {
        "horizontal" => ("#c6d6e7", &["price"]),
        "trend" => ("#e3b76b", &["points", "extend"]),
        "fib" => ("#739dde", &["points", "levels", "levelColors"]),
        "measure" => ("#40bba8", &["points", "axis"]),
        _ => return Err("不支持的画线类型"),
    };
    let map = raw.map().ok_or("画线字段不正确")?;
    if strict
        && map.keys().any(|k| {
            !matches!(
                k.as_str(),
                "id" | "timeframeScope" | "color" | "lineWidth" | "lineStyle" | "visible"
            ) && !extras.contains(&k.as_str())
        })
    {
        return Err("画线字段不正确");
    }
    let scope = map
        .get("timeframeScope")
        .map(|v| v.text())
        .unwrap_or(Some("current"));
    if strict && !matches!(scope, Some("all" | "current")) {
        return Err("周期显示范围须为 current 或 all");
    }
    let solid = matches!(kind, "trend" | "measure");
    let mut out = dict([
        ("id", Value::string(id)),
        (
            "timeframeScope",
            Value::string(if scope == Some("all") {
                "all"
            } else {
                "current"
            }),
        ),
    ]);
    for (key, default) in [
        ("color", Value::string(default_color)),
        ("lineWidth", Value::integer(if solid { 2 } else { 1 })),
        ("lineStyle", Value::integer(if solid { 0 } else { 2 })),
        ("visible", Value::Bool(true)),
    ] {
        let v = map.get(key).unwrap_or(&default);
        let ok = match key {
            "color" => color(v),
            "lineWidth" => matches!(v.small_int(), Some(1..=4)),
            "lineStyle" => matches!(v.small_int(), Some(0..=2)),
            _ => matches!(v, Value::Bool(_)),
        };
        if strict && !ok {
            return Err(STYLE);
        }
        out.insert(key.into(), if ok { v.clone() } else { default });
    }
    if kind == "horizontal" {
        let p = raw.field("price");
        if !p.number().is_some_and(|n| n > 0.) {
            return Err("价格必须大于零");
        }
        out.insert("price".into(), p.clone());
    } else {
        let pair = points(raw, kind == "measure")?;
        let same_time = pair[0].field("time").equal(pair[1].field("time"));
        let same_price = pair[0].field("price").equal(pair[1].field("price"));
        out.insert("points".into(), Value::List(pair));
        match kind {
            "measure" => {
                match raw.field("axis").text() {
                    Some("horizontal") if !same_time && same_price => {}
                    Some("vertical") if same_time && !same_price => {}
                    _ => return Err("水平测量须同价异时，垂直测量须同时异价"),
                }
                out.insert("axis".into(), raw.field("axis").clone());
            }
            "trend" => {
                let extend = map.get("extend").map(|v| v.text()).unwrap_or(Some("none"));
                let valid = matches!(extend, Some("none" | "left" | "right" | "both"));
                if strict && !valid {
                    return Err("延长方向不正确");
                }
                out.insert(
                    "extend".into(),
                    Value::string(if valid { extend.unwrap() } else { "none" }),
                );
            }
            _ => fib(map, &mut out, strict)?,
        }
    }
    Ok(Value::Object(out))
}

fn markets(raw: &Value) -> (Object, Object) {
    let mut root = raw.map().cloned().unwrap_or_default();
    let mut markets = match root.get("markets").and_then(Value::map).cloned() {
        Some(v) => v,
        None => {
            let old = std::mem::take(&mut root);
            root.insert("activeMarket".into(), Value::string("US"));
            dict([("US", Value::Object(old))])
        }
    };
    for k in ["US", "CN"] {
        if !markets.get(k).is_some_and(|v| v.map().is_some()) {
            markets.insert(k.into(), Value::object());
        }
    }
    (root, markets)
}

fn market_view(source: &Value) -> Object {
    let mut view = Object::new();
    for (kind, field) in KINDS {
        let mut groups = Object::new();
        if let Some(entries) = source.field(field).map() {
            for (key, rows) in entries {
                let Some(rows) = rows.array() else { continue };
                let mut ids = HashSet::new();
                let mut cleaned = Vec::new();
                for (i, v) in rows.iter().take(100).enumerate() {
                    let wrapped;
                    let raw = if kind == "horizontal" && v.number().is_some() {
                        wrapped = Value::Object(dict([("price", v.clone())]));
                        &wrapped
                    } else if v.array().is_some() {
                        wrapped = Value::Object(dict([("points", v.clone())]));
                        &wrapped
                    } else {
                        v
                    };
                    let id = raw
                        .field("id")
                        .text()
                        .filter(|id| valid_id(id) && !ids.contains(*id))
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("{kind}-{key}-{i}"));
                    if let Ok(item) = clean(raw, kind, &id, false) {
                        ids.insert(id);
                        cleaned.push(item);
                    }
                }
                groups.insert(key.clone(), Value::List(cleaned));
            }
        }
        view.insert(field.into(), Value::Object(groups));
    }
    let hidden = source
        .field("drawingsHidden")
        .map()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), Value::Bool(v.truth())))
        .collect();
    view.insert("drawingsHidden".into(), Value::Object(hidden));
    if let Some(folders) = source.field("drawingFolders").map() {
        view.insert("drawingFolders".into(), Value::Object(folders.clone()));
    }
    view
}
pub fn view(raw: &Value) -> Value {
    let (_, m) = markets(raw);
    let result = ["US", "CN"]
        .into_iter()
        .map(|k| (k.to_owned(), Value::Object(market_view(&m[k]))))
        .collect();
    Value::Object(dict([("markets", Value::Object(result))]))
}
pub fn merge(raw: &Value, source: &Value) -> Value {
    let (mut root, mut m) = markets(raw);
    let v = view(source);
    for k in ["US", "CN"] {
        let Value::Object(target) = m.get_mut(k).unwrap() else {
            unreachable!()
        };
        target.shift_remove("drawingFolders");
        target.extend(v.field("markets").field(k).map().unwrap().clone());
    }
    root.insert("markets".into(), Value::Object(m));
    Value::Object(root)
}
pub fn encoded(value: &Value, mode: Encoding) -> Option<String> {
    let raw = serde_json::value::to_raw_value(value).ok()?;
    let mut out = String::new();
    legacy_json::encode(&raw, &mut out, 0, mode)?;
    Some(out)
}

pub fn decode(cell: Option<rusqlite::types::Value>) -> Option<Value> {
    if let Some(cell) = cell {
        let bytes = legacy_json::json_bytes(cell)?;
        return Value::parse(serde_json::from_slice(&bytes).ok()?);
    }
    let config =
        std::env::var("DEFAULT_SYMBOLS").unwrap_or_else(|_| "US.SNDK,US.SNXX,US.SNDQ".into());
    Some(Value::Object(dict([
        (
            "symbols",
            Value::List(config.split(',').map(Value::string).collect()),
        ),
        ("layout", Value::integer(1)),
    ])))
}

pub fn next_revision(value: &str) -> Option<String> {
    let negative = value.starts_with('-');
    let mut digits = value.trim_start_matches('-').as_bytes().to_vec();
    for d in digits.iter_mut().rev() {
        if negative && *d == b'0' {
            *d = b'9';
        } else if !negative && *d == b'9' {
            *d = b'0';
        } else {
            *d = if negative { *d - 1 } else { *d + 1 };
            break;
        }
    }
    if !negative && digits.iter().all(|&d| d == b'0') {
        digits.insert(0, b'1');
    }
    let digits = std::str::from_utf8(&digits).ok()?.trim_start_matches('0');
    if digits.is_empty() {
        Some("0".into())
    } else {
        Some(format!("{}{digits}", if negative { "-" } else { "" }))
    }
}

pub fn save(
    path: &std::path::Path,
    value: &serde_json::value::RawValue,
    expected: Option<&str>,
) -> Option<Result<crate::http_reply::Reply, rusqlite::Error>> {
    use crate::http_reply::Reply;
    let value = Value::parse(value)?;
    if value.map().is_none() {
        return Some(Ok(Reply::detail(422, "工作区应为对象")));
    }
    let transaction = nas_market_settings::workspace(path, true, |raw, revision| {
        let prior = decode(raw).ok_or(())?;
        let rev = crate::public_settings::revision(revision).ok_or(())?;
        let expected = expected
            .filter(|s| *s != "null")
            .map(|s| if s == "-0" { "0" } else { s });
        let conflict = expected != Some(rev.as_str())
            && (expected.is_some() || rev != "0" && !rev.starts_with('-'));
        let merged = merge(&value, if conflict { &prior } else { &value });
        let rev = if view(&merged).equal(&view(&prior)) {
            rev
        } else {
            next_revision(&rev).ok_or(())?
        };
        let payload = encoded(&merged, Encoding::Workspace).ok_or(())?;
        if payload.len() > 1024 * 1024 {
            return Ok((Reply::detail(413, "工作区设置过大"), None));
        }
        let response = encoded(&merged, Encoding::SettingResponse).ok_or(())?;
        let json = format!(
            r#"{{"ok":true,"value":{response},"drawing_revision":{rev},"drawings_conflict":{conflict}}}"#
        );
        Ok::<_, ()>((Reply { code: 200, json }, Some((payload, rev))))
    });
    match transaction {
        Ok(Ok(reply)) => Some(Ok(reply)),
        Ok(Err(())) => None,
        Err(error) => Some(Err(error)),
    }
}
