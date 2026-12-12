//! Journal editor decisions. The host supplies storage snapshots, Intl dates and DOM selections.
use crate::{
    analytics_view::number,
    js_text::js_space,
    review_tokens::{symbol, tokens},
    scan_panel::{items, query_field, string},
};
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashSet};

fn space(c: char) -> bool {
    c.len_utf16() == 1 && js_space(c as u16)
}
pub(super) fn trim(s: &str) -> &str {
    s.trim_matches(space)
}
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}
fn clean(s: &str, limit: usize, replace: &str) -> String {
    let safe = s.replace(['[', ']', '|', '\r', '\n'], replace);
    let value = if replace.is_empty() {
        trim(&safe)
    } else {
        &safe
    };
    let mut remaining = limit;
    value
        .chars()
        .take_while(|c| {
            if let Some(n) = remaining.checked_sub(c.len_utf16()) {
                remaining = n;
                true
            } else {
                false
            }
        })
        .collect()
}
fn normalize(raw: &str, market: &str) -> Result<String, &'static str> {
    let mut code = trim(raw).to_uppercase();
    if market == "US" {
        if code.starts_with("SH.") || code.starts_with("SZ.") {
            return Err("此处只能关联美股标的");
        }
        if !code.starts_with("US.") {
            code.insert_str(0, "US.")
        }
    } else if code.len() == 6 && code.bytes().all(|c| c.is_ascii_digit()) {
        code.insert_str(0, if code.starts_with('6') { "SH." } else { "SZ." });
    }
    if symbol(&code, market) {
        Ok(code)
    } else if market == "CN" {
        Err("请输入 A 股代码，如 SH.600519 或 SZ.000001")
    } else {
        Err("请输入美股代码，如 AAPL；类别股请使用点号，如 BRK.B")
    }
}

fn links(body: &str, market: &str) -> Vec<Value> {
    let mut end = 0;
    let mut offset = 0;
    let mut links = Vec::new();
    for t in tokens(body) {
        let label = t.label.unwrap_or("");
        let mut link = if symbol(t.key, market) && units(label) <= 80 {
            json!({"symbol":t.key.to_ascii_uppercase(),"name":trim(label)})
        } else {
            let Some((kind @ ("plan" | "fill"), id)) = t.key.split_once(':') else {
                continue;
            };
            if id.len() != 32
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                || units(label) > 160
            {
                continue;
            }
            let label = if label.is_empty() {
                format!(
                    "{} {}",
                    if kind == "plan" { "计划" } else { "成交" },
                    &id[..8]
                )
            } else {
                label.into()
            };
            json!({"kind":kind,"id":id,"label":label})
        };
        offset += units(&body[end..t.span.start]);
        let length = units(&body[t.span.start..t.span.end]);
        link["index"] = json!(offset);
        link["length"] = json!(length);
        links.push(link);
        end = t.span.end;
        offset += length;
    }
    links
}

fn journal(d: &Value) -> Value {
    let v = &d["value"];
    let mut mentioned = IndexMap::<String, String>::new();
    let mut refs = IndexMap::new();
    for key in ["context", "reason", "lesson", "plan"] {
        for link in links(string(&v[key]), string(&d["market"])) {
            if let Some(code) = link["symbol"].as_str() {
                let name = mentioned.entry(code.into()).or_default();
                if name.is_empty() {
                    *name = string(&link["name"]).into()
                }
            } else {
                refs.insert(
                    format!("{}:{}", string(&link["kind"]), string(&link["id"])),
                    link,
                );
            }
        }
    }
    let mut codes: HashSet<_> = mentioned.keys().map(String::as_str).collect();
    codes.extend(items(&v["symbols"]).iter().map(|s| string(&s["symbol"])));
    let titles: std::collections::HashMap<_, _> = items(&d["previous"])
        .iter()
        .map(|v| (string(&v["id"]), string(&v["title"])))
        .collect();
    let mut rules = Vec::new();
    for rule in items(&d["rules"]) {
        let id = string(&rule["id"]);
        let checked = items(&v["violations"]).contains(&rule["id"]);
        if checked || rule["active"] == true {
            let title = titles
                .get(id)
                .copied()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| string(&rule["title"]));
            rules.push(json!({"id":id,"title":title,"checked":checked,"active":rule["active"]}));
        }
    }
    json!({"mentioned":mentioned.iter().map(|(symbol,name)|json!({"symbol":symbol,"name":name})).collect::<Vec<_>>(),
           "symbolCount":codes.len(),"rules":rules,"citations":refs.into_values().collect::<Vec<_>>()})
}

fn edit(action: &str, d: &Value) -> Result<Value, &'static str> {
    let mut reference = string(&d["reference"]).to_string();
    if action == "weekly" {
        let summary = string(&d["summary"]);
        let result = if summary.is_empty() {
            reference
        } else {
            format!("{summary}\n{reference}")
        };
        if units(&result) > 5000 {
            return Err("周总结已达字数上限，请缩短后再引用");
        }
        return Ok(json!(result));
    }
    let mention = action != "insertCitation";
    if mention {
        let code = normalize(string(&d["raw"]), string(&d["market"]))?;
        if action == "normalize" {
            return Ok(json!(code));
        }
        let name = string(&d["name"]);
        let name = if name.is_empty() {
            string(&d["fallback"])
        } else {
            name
        };
        if action == "note" {
            let symbols = items(&d["symbols"]);
            if symbols.iter().any(|v| v["symbol"] == code) {
                return Err("这个标的已经添加");
            }
            if symbols.len() >= 50 {
                return Err("每天最多关联 50 个标的");
            }
            return Ok(json!({"symbol":code,"name":name,"note":""}));
        }
        let label = clean(name, 80, "");
        reference = if label.is_empty() {
            format!("[[{code}]]")
        } else {
            format!("[[{code}|{label}]]")
        };
    }
    let body = string(&d["body"]);
    let mut text: Vec<u16> = body.encode_utf16().collect();
    let pos = |key: &str, default: usize| {
        d[key]
            .as_u64()
            .map_or(default, |n| (n as usize).min(text.len()))
    };
    let start = pos("start", text.len());
    let end = pos("end", start).max(start);
    if mention && start > 0 && !js_space(text[start - 1]) {
        reference.insert(0, ' ')
    }
    reference.push(' ');
    let cursor = start + units(&reference);
    if cursor + text.len() - end > 5000 {
        return Err(if mention {
            "复盘正文已接近 5000 字，请缩短正文后再插入"
        } else {
            "正文已达字数上限，请缩短后再引用"
        });
    }
    text.splice(start..end, reference.encode_utf16());
    Ok(json!({"context":String::from_utf16_lossy(&text),"cursor":cursor}))
}

// Keep original JS objects in the host. A late receipt must never replace another
// editor's draft, or discard edits made while a save was pending.
fn draft(d: &Value) -> Value {
    let latest = &d["latest"];
    let revision = latest["revision"].as_f64();
    let base = d["base"].as_f64().unwrap_or(0.);
    let ours = latest["owner"] == d["owner"];
    let same = ours && latest["lineage"] == d["lineage"];
    let dirty = revision.is_some() && latest["saved"] != true;
    let newer = revision.is_some_and(|n| n > base);
    let ack = if revision.is_none() {
        "commit"
    } else if !same {
        "keep"
    } else if d["equal"] == true {
        "commit"
    } else if revision == Some(base) {
        "advance"
    } else {
        "keep"
    };
    json!({"ack":ack,"restore":dirty||newer,"dirty":dirty,"reuse":ours && !string(&latest["lineage"]).is_empty(),
        "discard":latest["saved"]==true && !newer,
        "revision":if same && newer{revision.unwrap_or(base)}else{base}})
}

const PAGE: u64 = 40;
fn picker(d: &Value) -> Value {
    let market = string(&d["market"]);
    let s = &d["state"];
    let mut kind = s["kind"].as_str().unwrap_or("fill");
    let mut query = string(&s["query"]).to_owned();
    let mut offset = s["offset"].as_u64().unwrap_or(0);
    let mut open = s["open"] == true;
    match string(&d["event"]) {
        "toggle" => open = !open,
        "kind" => {
            kind = string(&d["kind"]);
            offset = 0
        }
        "filter" => {
            query = trim(string(&d["search"])).to_uppercase();
            offset = 0
        }
        "previous" => offset = offset.saturating_sub(PAGE),
        "next" => offset = d["next"].as_u64().unwrap_or(offset),
        _ => {}
    }
    let mut path = format!("ledger/book?market={market}&limit={PAGE}&offset={offset}");
    if !query.is_empty() {
        path.push_str("&symbol=");
        path.push_str(&query_field(&query))
    }
    json!({"open":open,"path":path,"query":query,"kind":kind,"offset":offset})
}
fn choices(d: &Value) -> Value {
    let kind = string(&d["kind"]);
    let plan = kind == "plan";
    let heading = if plan { "计划" } else { "成交" };
    let mut options = Vec::new();
    for (i, item) in items(&d["page"][if plan { "plans" } else { "fills" }])
        .iter()
        .enumerate()
    {
        let id = string(&item["id"]);
        let read = |k: &str| string(&item[k]);
        let trade;
        let fields = if plan {
            vec![read("symbol"), read("period"), read("trigger")]
        } else {
            let side = match read("side") {
                "BUY" => "买入",
                "SELL" => "卖出",
                "SELL_SHORT" => "卖空",
                "BUY_BACK" => "买回",
                other => other,
            };
            let n = |k: &str| {
                item[k]
                    .as_f64()
                    .map_or_else(|| "undefined".to_owned(), |v| number(v, -1))
            };
            trade = format!("{side} {} @ {}", n("qty"), n("price"));
            let code = if read("code").is_empty() {
                read("symbol")
            } else {
                read("code")
            };
            vec![code, string(&d["dates"][i]), &trade, read("account")]
        };
        let desc = fields
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let label = clean(&format!("{heading} · {desc}"), 150, " ");
        options.push(
            json!({"id":id,"description":desc,"reference":format!("[[{kind}:{id}|{label}]]")}),
        );
    }
    json!({"items":options,"empty":format!("本页没有{heading}。"),"next":d["page"]["next_offset"]})
}

fn dispatch(action: &str, d: &Value) -> Value {
    match action {
        "normalize" | "note" | "insertMention" | "insertCitation" | "weekly" => {
            edit(action, d).unwrap_or_else(|e| json!({"error":e}))
        }
        "links" => Value::Array(links(string(&d["text"]), string(&d["market"]))),
        "mentions" => Value::Array(
            links(string(&d["text"]), string(&d["market"]))
                .into_iter()
                .filter(|v| v["symbol"].is_string())
                .collect(),
        ),
        "journal" => journal(d),
        "book" => crate::trade_book::dispatch(d),
        "draft" => draft(d),
        "picker" => picker(d),
        "choices" => choices(d),
        _ => crate::review_dashboard::dispatch(action, d),
    }
}
thread_local! { static BUFFER:RefCell<(Vec<u8>,Vec<u8>)>=RefCell::default(); }
#[no_mangle]
pub extern "C" fn review_input(n: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|(input, _)| {
        input.resize(n, 0);
        input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn review_output() -> *const u8 {
    BUFFER.with_borrow_mut(|(input, out)| {
        let request: Value = serde_json::from_slice(input).unwrap_or_default();
        *out = serde_json::to_vec(&dispatch(string(&request[0]), &request[1])).unwrap_or_default();
        out.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn review_len() -> usize {
    BUFFER.with_borrow(|(_, out)| out.len())
}
