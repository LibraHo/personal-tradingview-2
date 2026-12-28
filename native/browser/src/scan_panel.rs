//! One instance per mounted scanner. The host provides randomness and HTTP,
//! while request identity survives retries until the server returns a receipt.
use crate::scan_history::{status, text, truth};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

pub(super) fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn belongs(market: &str, symbol: &str) -> bool {
    if market == "US" {
        symbol.starts_with("US.")
    } else {
        symbol.starts_with("SH.") || symbol.starts_with("SZ.")
    }
}
pub(super) fn market(scope: &Value) -> &str {
    if let Some(m) = scope["market"].as_str().filter(|m| !m.is_empty()) {
        return m;
    }
    let codes = items(&scope["symbols"]);
    let groups = items(&scope["groups"]);
    for (m, prefix) in [("US", "US:"), ("CN", "CN:")] {
        if (!codes.is_empty() && codes.iter().all(|v| belongs(m, string(v))))
            || (!groups.is_empty() && groups.iter().all(|v| string(v).starts_with(prefix)))
        {
            return m;
        }
    }
    "mixed"
}

fn watch_scope(scope: &Value, symbol: &Value) -> bool {
    let symbols = items(&scope["symbols"]);
    scope["kind"] == "symbols" && symbols.len() == 1 && symbols[0] == *symbol
}

// Convert a plan snapshot to the same rules the background scanner executes.
fn trade_watch(d: &Value) -> Value {
    let group = &d["conditions"];
    let rows = items(&group["items"]);
    let mut rules = Vec::new();
    let price = json!({"name":"PRICE","line":"close"});
    let number = |v:&Value| json!({"name":"NUMBER","value":v});
    let mut period = &d["period"];
    let mut live = true;
    if rows.is_empty() {
        if !d["price"].as_f64().is_some_and(|v| v > 0.) {
            return json!({"error":"请先填写价格或添加指标条件"});
        }
        rules.push(json!({"left":price,"op":d["op"],"right":number(&d["price"])}));
    } else {
        period = &rows[0]["period"];
        live = rows[0]["confirmation"] == "live";
        for row in rows {
            if row["confirmation"] != rows[0]["confirmation"] {
                return json!({"error":"同一提醒请统一使用收盘确认或盘中预览"});
            }
            let signal = string(&row["signal"]);
            if row["source"]=="TREND" && (!matches!(signal,"above"|"below") || crate::plan_controls::trend(&row["params"]).is_none()) { return json!({"error":"请选择有效的趋势线和穿越方向"}); }
            let op = if row["source"]=="TREND" {if signal=="above" {"cross_above"} else {"cross_below"}} else if matches!(signal,"below"|"bearish") {"lte"} else {"gte"};
            let source = string(&row["source"]);
            let indicator = |line:&str| json!({"name":source,"line":line,"params":row["params"]});
            let value = number(&row["threshold"]);
            let (left,right) = match source {
                "PRICE" => (price.clone(),value),
                "TREND" => (price.clone(),indicator("main")),
                "CHANLUN" => {
                    if signal.ends_with("_LOCKED") { live = false; }
                    (indicator(signal),number(&json!(1)))
                },
                "MACD" => (indicator("macd"),indicator("signal")),
                "RSI" => (indicator("main"),value),
                "SIXPULSE" => (indicator(if signal=="reds" {"REDS"} else {"GREENS"}),value),
                "SMA"|"EMA"|"BOLL" => (price.clone(),indicator(string(&row["line"]))),
                _ => return json!({"error":format!("后台暂不支持 {source}，请单独设置价格提醒")}),
            };
            let mut rule=json!({"left":left,"op":op,"right":right});
            if &row["period"] != period {
                rule["period"]=row["period"].clone();
            }
            rules.push(rule);
        }
    }
    json!({"name":d["name"],"rules":rules,"periods":[period],"live":live,"lookback":1,
           "join":if group["join"]=="any" {"any"} else {"all"}})
}

fn watch_state(d: &Value) -> Value {
    let busy = string(&d["busy"]);
    let mutating = matches!(busy, "save" | "toggle" | "delete");
    let instruction = string(&d["instruction"])
        .trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'));
    let generate=(busy.is_empty() && d["tab"]=="ai" && !instruction.is_empty()).then(||json!({
        "symbol":d["symbol"],"period":d["period"],"mode":"regular","watch_instruction":instruction
    }));
    let can_start =
        busy.is_empty() && d["tab"] != "saved" && d["hasPlan"] == true && !truth(&d["issue"]);
    json!({"mutating":mutating,"canStart":can_start,"generate":generate,"poll":if d["tab"]=="saved"{10000}else{0}})
}

// Keep browser objects in place. A null slot inserts the creation receipt;
// a toggle merges only the matching row, and deletion removes all copies.
fn watch_receipt(d: &Value) -> Value {
    let op = string(&d["op"]);
    let id = &d["id"];
    if op != "delete" && (id != &d["resultId"] || !watch_scope(&d["scope"], &d["symbol"])) {
        return json!({"error":"提醒回执与当前标的不匹配，请重新读取提醒。"});
    }
    let mut rows = Vec::new();
    if op == "save" {
        rows.push(None)
    }
    for (index, prior) in items(&d["ids"]).iter().enumerate() {
        if prior != id || op == "toggle" {
            rows.push(Some(index));
        }
    }
    json!({"rows":rows,"merge":if op=="toggle"{id.clone()}else{Value::Null}})
}

fn preset(d: &Value) -> Value {
    let kind = string(&d["kind"]);
    let base = &d["base"];
    let mut red = base.clone();
    red["op"] = json!("eq");
    let mut green = red.clone();
    green["left"]["line"] = json!("GREENS");
    green["right"]["value"] = json!(3);
    let (name, rules) = match kind {
        "reach" => ("刚变六红", json!([base])),
        "green3" | "green3plus" => {
            let exact = kind == "green3";
            green["name"] = json!(if exact {
                "刚变三绿"
            } else {
                "刚达到至少三绿"
            });
            green["op"] = json!(if exact { "enter_eq" } else { "reach" });
            (
                if exact {
                    "刚变三绿（恰好三个）"
                } else {
                    "刚达到至少三绿"
                },
                json!([green]),
            )
        }
        "state" => ("当前六红（持续满足）", json!([red])),
        "streak" => {
            red["temporal"] = json!("streak");
            red["min_count"] = json!(2);
            red["max_count"] = json!(3);
            ("连续六红第 2–3 根", json!([red]))
        }
        "return" => {
            green["op"] = json!("gte");
            green["offset"] = json!(1);
            green["temporal"] = json!("streak");
            green["min_count"] = json!(1);
            green["max_count"] = json!(1);
            let mut prior = red.clone();
            prior["offset"] = json!(2);
            prior["temporal"] = json!("streak");
            prior["min_count"] = json!(3);
            prior["max_count"] = Value::Null;
            (
                "六红至少 3 根 → 三绿 1 根 → 六红",
                json!([red, green, prior]),
            )
        }
        _ => {
            let line = match kind {
                "YAOGU_BUY" => "买入",
                "YAOGU_START" => "启动",
                "YAOGU_TRACK" => "追踪",
                "CHIEF_RESONANCE" => "共振",
                "HAOYUNLAI_WAVE" => "转强确认",
                _ => return Value::Null,
            };
            red["left"] = d["formula"].clone();
            red["left"]["line"] = json!(line);
            red["right"]["value"] = json!(1);
            (
                if kind == "CHIEF_RESONANCE" {
                    "主力共振"
                } else {
                    string(&d["label"])
                },
                json!([red]),
            )
        }
    };
    json!({"rules":rules,"name":name,"period":d["period"]})
}

fn explicit_codes(input: &str) -> impl Iterator<Item = &str> {
    input
        .split(|c: char| c == ',' || c == '，' || c.is_whitespace() || c == '\u{feff}')
        .filter(|s| !s.is_empty())
}

fn board_mode(scope: &str) -> bool {
    matches!(scope, "members" | "sectors")
}

fn scope_view(d: &Value) -> Value {
    let scope = string(&d["scope"]);
    let market = string(&d["market"]);
    let boards = board_mode(scope);
    let etf = market == "US" && scope == "sectors";
    let kind = match string(&d["kind"]) {
        "etf" if !etf && boards => "industry",
        value => value,
    };
    let path = boards.then(|| {
        format!(
            "/api/radar/catalog?market={}&kind={}",
            query_field(market),
            query_field(kind)
        )
    });
    let picked = explicit_codes(string(&d["explicit"])).collect::<Vec<_>>();
    let active = if scope == "all" {
        items(&d["groups"])
            .iter()
            .map(|g| string(&g["id"]))
            .collect::<Vec<_>>()
    } else {
        items(&d["chosen"]).iter().map(string).collect()
    };
    let checked = active.iter().copied().collect::<HashSet<_>>();
    let groups = items(&d["groups"])
        .iter()
        .map(|g| {
            let count = items(&g["symbols"])
                .iter()
                .map(string)
                .collect::<HashSet<_>>()
                .len();
            json!({"count":count,"selected":checked.contains(string(&g["id"]))})
        })
        .collect::<Vec<_>>();
    json!({"path":path,"etf":etf,"kind":kind,"watchlist":matches!(scope,"all"|"groups"),
        "picked":picked,"active":active,"groups":groups})
}

fn scope_edit(d: &Value) -> Value {
    match string(&d["op"]) {
        "source" => {
            let next = string(&d["next"]);
            let boards = board_mode(string(&d["scope"]));
            let mut edit = json!({"scope":next});
            if (!boards && board_mode(next)) || (boards && next == "symbols") {
                edit["explicit"] = json!("");
            }
            if next == "members" && d["kind"] == "etf" {
                edit["kind"] = json!("industry")
            }
            edit
        }
        "all" => json!({"scope":"all","chosen":[]}),
        "none" => json!({"scope":"groups","chosen":[]}),
        "clear" => json!({"explicit":""}),
        "group" | "board" => {
            let id = string(&d["id"]);
            let mut rows = items(&d["selected"]).iter().map(string).collect::<Vec<_>>();
            if d["checked"] == true {
                // Preserve first encounter order, including existing picks.
                let mut seen = HashSet::new();
                rows.push(id);
                rows.retain(|&value| seen.insert(value));
            } else {
                rows.retain(|&value| value != id)
            }
            if d["op"] == "group" {
                json!({"scope":"groups","chosen":rows})
            } else {
                json!({"explicit":rows.join(",")})
            }
        }
        _ => Value::Null,
    }
}

fn board_page(d: &Value) -> Value {
    const SIZE: usize = 40;
    let query = string(&d["query"]).to_lowercase();
    let selected = items(&d["picked"])
        .iter()
        .map(string)
        .collect::<HashSet<_>>();
    let rows = items(&d["rows"]);
    let matches = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            (query.is_empty()
                || format!("{} {}", string(&row[0]), string(&row[1]))
                    .to_lowercase()
                    .contains(&query))
            .then_some(i)
        })
        .collect::<Vec<_>>();
    let total = matches.len();
    let pages = total.div_ceil(SIZE).max(1);
    let page = (d["page"].as_u64().unwrap_or_default() as usize).min(pages - 1);
    let visible = matches
        .iter()
        .skip(page * SIZE)
        .take(SIZE)
        .map(|&i| json!({"index":i,"selected":selected.contains(string(&rows[i][1]))}))
        .collect::<Vec<_>>();
    json!({"rows":visible,"total":total,"page":page,"pages":pages,
        "prev":page.checked_sub(1),"next":(page+1<pages).then_some(page+1)})
}

fn selection(d: &Value) -> Value {
    let mode = string(&d["scope"]);
    let chosen = items(&d["chosen"]);

    let selected: Vec<_> = items(&d["groups"])
        .iter()
        .filter(|group| match mode {
            "groups" => chosen.contains(&group["id"]),
            "all" => !string(&group["id"]).starts_with("radar-selection-"),
            "favorites" => string(&group["id"]).ends_with(":radar-favorites"),
            _ => false,
        })
        .collect();
    let mut target = match mode {
        "groups"
            if selected
                .iter()
                .any(|g| string(&g["id"]).starts_with("radar-selection-")) =>
        {
            let mut seen = HashSet::new();
            let codes: Vec<_> = selected
                .iter()
                .flat_map(|g| items(&g["symbols"]))
                .filter(|v| seen.insert(string(v)))
                .collect();
            json!({"kind":"symbols","symbols":codes})
        }
        "groups" => json!({"kind":"groups","groups":chosen}),
        "members" | "symbols" | "sectors" => {
            let codes: Vec<_> = explicit_codes(string(&d["explicit"]))
                .map(str::to_uppercase)
                .collect();
            if mode == "sectors" {
                json!({"kind":"symbols","selection":"sectors","symbols":codes})
            } else {
                json!({"kind":mode,"symbols":codes})
            }
        }
        _ => json!({"kind":mode}),
    };
    target["market"] = d["market"].clone();
    let empty = match string(&target["kind"]) {
        "groups" => items(&target["groups"]).is_empty(),
        "symbols" | "members" => items(&target["symbols"]).is_empty(),
        _ => false,
    };
    // A radar selection resolves to an explicit symbol snapshot, even
    // when combined with named lists. It has no server group to wait for.
    let grouped = matches!(string(&target["kind"]), "groups" | "all" | "favorites");
    let ready = if grouped {
        selected.iter().any(|g| !items(&g["symbols"]).is_empty())
    } else {
        !empty
    };
    json!({"target":target,"grouped":grouped,"ready":ready,"empty":empty})
}

fn editor(d: &Value) -> Value {
    let plan = &d["plan"];
    let scope = &plan["scope"];
    let m = string(&d["market"]);
    let prefix = format!("{m}:");
    let old = !truth(&scope["market"]);
    let symbols = items(&scope["symbols"])
        .iter()
        .map(string)
        .filter(|s| belongs(m, s))
        .collect::<Vec<_>>();
    let groups = items(&scope["groups"])
        .iter()
        .filter(|g| string(g).starts_with(&prefix))
        .collect::<Vec<_>>();
    let message = if old {
        format!(
            "已按{}载入旧方案副本。",
            if m == "US" { "美股" } else { "沪深 A 股" }
        )
    } else {
        format!(
            "已载入「{}」 · 版本 {}",
            text(&plan["name"]),
            text(&plan["version"])
        )
    };
    json!({"id": if old {""}else{string(&plan["id"])}, "message":message,
           "scope": if scope["selection"]=="sectors" {"sectors"}else{string(&scope["kind"])},
           "chosen":groups,"explicit":symbols.join(","),"live":plan["live"].as_bool().unwrap_or(true)})
}

fn library(d: &Value) -> Value {
    let m = string(&d["market"]);
    let mut visible = vec![];
    let mut eligible = vec![];
    let mut active = None;
    let mut selected = None;
    let plans = items(&d["plans"]);
    for (i, p) in plans.iter().enumerate() {
        let scope = &p["scope"];
        if scope["selection"] == "watch" || (truth(&scope["market"]) && scope["market"] != m) {
            continue;
        }
        visible.push(i);
        if p["id"] == d["id"] {
            active = Some(i);
        }
        if market(scope) == m {
            eligible.push(i);
            if selected.is_none() || p["id"] == d["monitorPlanId"] {
                selected = Some(i);
            }
        }
    }
    let same = active.is_some_and(|i| {
        let saved = &plans[i];
        d["draft"].as_object().is_some_and(|fields| {
            fields.iter().all(|(key, value)| {
                if key == "scope" {
                    value.as_object().is_some_and(|scope| {
                        scope.iter().all(|(k, v)| saved["scope"].get(k) == Some(v))
                    })
                } else {
                    saved.get(key) == Some(value)
                }
            })
        })
    });
    json!({"visible":visible,"eligible":eligible,"active":active,"selected":selected,"matchesSaved":same})
}

fn job(d: &Value) -> Value {
    let code = string(&d["status"]);
    let running = matches!(code, "queued" | "running" | "pausing" | "cancelling");
    let pending = items(&d["signals"]).iter().any(|s| {
        items(&s["deliveries"])
            .iter()
            .any(|delivery| matches!(string(&delivery["status"]), "pending" | "sending" | "retry"))
    });
    let message = match code {
        "pausing" => "正在暂停，当前数据请求结束后停止。",
        "cancelling" => "正在取消，当前数据请求结束后停止。",
        other => status(other),
    };
    let empty = match code {
        _ if running => "任务尚未完成，命中结果会陆续显示。",
        "paused" => "任务已暂停，点击“继续任务”完成剩余标的。",
        "cancelled" => "扫描已取消，已完成部分没有命中。",
        "failed" | "interrupted" => "本次扫描未正常完成，请查看下方原因。",
        _ if truth(&d["failures"]) => "已完成部分暂无命中；另有标的数据异常。",
        _ => "本次没有找到符合条件的标的。",
    };
    let rows: Vec<_> = items(&d["results"])
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            (r[0] == "matched"
                && truth(&r[1])
                && r[2] != false
                && belongs(string(&d["market"]), string(&r[3])))
            .then_some(i)
        })
        .collect();
    json!({"pollMs":if running||pending {2500}else{0},"retry":matches!(code,"partial"|"failed"),
        "message":message,"empty":empty,"rows":rows})
}

#[derive(Default)]
struct Panel {
    input: Vec<u8>,
    output: Vec<u8>,
    busy: bool,
    view: Option<Value>,
    epochs: HashMap<String, u64>,
    run: Option<(Value, String)>,
    monitor: Option<(Value, String)>,
}
fn reserve(pending: &mut Option<(Value, String)>, key: Value, candidate: &Value) -> String {
    if let Some((previous, id)) = pending {
        if *previous == key {
            return id.clone();
        }
    }
    let id = text(candidate);
    *pending = Some((key, id.clone()));
    id
}

// Match URLSearchParams for opaque pagination cursors, including spaces,
// non-ASCII monitor identifiers and '+' in time exponents.
pub(super) fn query_field(input: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in input.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' => out.push(byte as char),
            b if b.is_ascii_alphanumeric() => out.push(b as char),
            _ => write!(out, "%{byte:02X}").unwrap(),
        }
    }
    out
}

fn preview_rows(d: &Value) -> Value {
    let query = string(&d["query"]).to_lowercase();
    let matches: Vec<_> = items(&d["rows"])
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let code = string(&r["symbol"]);
            let name = string(&r["name"]);
            let alias = string(&d["names"][code]);
            let found = query.is_empty()
                || format!("{name} {code}").to_lowercase().contains(&query)
                || (!alias.is_empty() && alias.to_lowercase().contains(&query));
            found.then(|| {
                json!({"index":i,"name":if alias.is_empty(){name}else{alias},
            "groups":items(&r["groups"]).iter().map(string).collect::<Vec<_>>().join("、")})
            })
        })
        .collect();
    Value::Array(matches)
}

impl Panel {
    fn next(&mut self, channel: &str) -> u64 {
        let ticket = self.epochs.entry(channel.into()).or_default();
        *ticket += 1;
        *ticket
    }

    // Navigation invalidates responses, not server writes. Keep the write
    // lock and idempotency keys until the original submission is settled.
    fn activate(&mut self, d: &Value) -> u64 {
        let view = &d["view"];
        if self.view.as_ref() != Some(view) {
            let old = self.view.as_ref();
            let page_changed =
                old.is_none_or(|v| v["market"] != view["market"] || v["tab"] != view["tab"]);
            let filter_changed = old
                .is_none_or(|v| v["monitor"] != view["monitor"] || v["cursor"] != view["cursor"]);
            if page_changed || filter_changed {
                self.next("history");
            }
            if page_changed {
                self.next("monitors");
                self.next("detail");
            }
            // Opening the create dialog requests a fresh plan library.
            if page_changed || view["tab"] == "monitors" {
                self.next("plans");
            }
            self.next("open");
            self.view = Some(view.clone());
            self.next("view");
        }
        self.epochs["view"]
    }

    fn resolve_job(&mut self, d: &Value) -> Value {
        if self.busy || self.epochs.get("open").copied() != d["ticket"].as_u64() {
            return Value::Null;
        }
        let monitor = self.view.as_ref().and_then(|v| v["monitor"].as_str());
        let clear = monitor.is_some_and(|id| !id.is_empty() && d["monitor"] != id);
        self.next("open");
        self.next("detail");
        json!({"clear":clear})
    }

    fn read(&mut self, d: &Value) -> Value {
        let (channel, path, delay) = match string(&d["tab"]) {
            "configure" => ("plans", "plans".to_owned(), 0),
            "monitors" => ("monitors", "monitors".to_owned(), 5000),
            "history" => {
                let mut path = format!(
                    "jobs?limit=50&market={}&include_mixed=true",
                    query_field(string(&d["market"]))
                );
                for (param, key) in [("monitor_id", "monitor"), ("cursor", "cursor")] {
                    if truth(&d[key]) {
                        path.push_str(&format!("&{param}={}", query_field(string(&d[key]))));
                    }
                }
                ("history", path, 5000)
            }
            "detail" => ("detail", format!("jobs/{}", string(&d["id"])), 0),
            "open" => ("open", format!("jobs/{}", string(&d["id"])), 0),
            _ => return Value::Null,
        };
        json!({"channel":channel,"path":path,"ticket":self.next(channel),"delay":delay})
    }

    fn saved(&mut self, d: &Value) -> Value {
        // Discard any older library snapshot as soon as the write is acknowledged.
        self.next("plans");
        let index = items(&d["ids"]).iter().position(|id| id == &d["id"]);
        json!({"index":index,"message":format!("方案已保存到 NAS · 版本 {}",d["version"])})
    }
}

impl Panel {
    fn apply(&mut self, mut d: Value) -> Value {
        match string(&d["event"]) {
            "groups" => {
                let m = text(&d["market"]);
                for group in d["groups"].as_array_mut().into_iter().flatten() {
                    if let Some(codes) = group["symbols"].as_array_mut() {
                        codes.retain(|s| belongs(&m, string(s)));
                    }
                }
                d["groups"].take()
            }
            "list" => crate::monitor_list::view(&d),
            "page" => crate::monitor_list::page(&d),
            "change" => crate::monitor_list::change(&d),
            "preset" => preset(&d),
            "busy" => json!(self.busy),
            "watchState" => watch_state(&d),
            "watchReceipt" => watch_receipt(&d),
            "watches" => json!(items(&d["scopes"])
                .iter()
                .enumerate()
                .filter_map(|(i, scope)| { watch_scope(scope, &d["symbol"]).then_some(i) })
                .collect::<Vec<_>>()),
            "tradeWatch" => trade_watch(&d),
            "watchPlan" => {
                if d["tab"] == "ai" {
                    return d["draft"].take();
                }
                let signal = &d["signal"];
                let (name, rule) = if signal.is_null() {
                    ("自定义条件".into(), &d["custom"])
                } else {
                    (
                        format!("{} · {}", text(&d["group"]), text(&signal["label"])),
                        &signal["rule"],
                    )
                };
                let locked = ["left", "right"].iter().any(|&key|
                    rule[key]["name"] == "CHANLUN" && string(&rule[key]["line"]).ends_with("_LOCKED"));
                json!({"name":name,"rules":[rule],"periods":[d["period"]],"live":!locked && truth(&d["live"]),"lookback":1,"join":"all"})
            }
            "watch" => {
                if d["plan"].is_null() || truth(&d["issue"]) {
                    return Value::Null;
                }
                let mut config = d["timing"].clone();
                config["symbol"] = d["symbol"].clone();
                config["plan"] = d["plan"].clone();
                config["event_mode"] = d["eventMode"].clone();
                config["push_channel_ids"] = d["pushIds"].clone();
                let id = reserve(&mut self.monitor, config.clone(), &d["candidate"]);
                config["request_id"] = json!(id);
                config
            }
            "market" => json!(market(&d["scope"])),
            "selection" => selection(&d),
            "library" => library(&d),
            "editor" => editor(&d),
            "job" => job(&d),
            "tasks" => json!(items(&d["scopes"])
                .iter()
                .enumerate()
                .filter_map(|(i, scope)| {
                    let m = market(scope);
                    (m == "mixed" || d["market"] == m).then_some(i)
                })
                .collect::<Vec<_>>()),
            "activate" => json!(self.activate(&d)),
            "resolveJob" => self.resolve_job(&d),
            "begin" => {
                if self.busy {
                    return json!(false);
                }
                self.next("open");
                self.busy = true;
                json!(true)
            }
            "end" => {
                self.busy = false;
                Value::Null
            }
            "next" => json!(self.next(string(&d["channel"]))),
            "read" => self.read(&d),
            "scopeView" => scope_view(&d),
            "scopeEdit" => scope_edit(&d),
            "boardPage" => board_page(&d),
            "previewRows" => preview_rows(&d),
            "ready" => json!({"waiting":truth(&d["loading"])||d["key"]!=d["previewKey"],
                "canSave":truth(&d["scope"])&&truth(&d["rules"])&&truth(&d["periods"])}),
            "save" => {
                let copy = truth(&d["copy"]);
                let update = !copy && truth(&d["id"]);
                let path = if update {
                    format!("plans/{}", string(&d["id"]))
                } else {
                    "plans".into()
                };
                let name = if copy {
                    string(&d["copyName"])
                        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                } else {
                    string(&d["name"])
                };
                json!({"path":path,"method":if update{"PUT"}else{"POST"},"name":name})
            }
            "saved" => self.saved(&d),
            "jobAction" => {
                let id = string(&d["id"]);
                let op = string(&d["op"]);
                if !matches!(op, "pause" | "resume" | "cancel" | "retry") {
                    return Value::Null;
                }
                json!({"path":format!("jobs/{id}/{op}"),"show":op=="retry"||d["selected"]==d["id"]})
            }
            "current" => {
                json!(self.epochs.get(string(&d["channel"])).copied() == d["ticket"].as_u64())
            }
            "run" => {
                let key = json!([d["id"], d["version"], d["force"], d["groups"]]);
                let id = reserve(&mut self.run, key, &d["candidate"]);
                json!({"path":format!("plans/{}/run",text(&d["id"])),"body":{"request_id":id,"force":d["force"]}})
            }
            "submitted" => {
                self.run = None;
                json!(if !truth(&d["reused"]) {
                    "后台任务已创建，可查看进度、暂停或取消。"
                } else if d["reason"] == "fresh_result" {
                    "已复用已有结果；需要更新行情时点击“重新扫描”。"
                } else {
                    "已找到相同任务，继续跟踪原任务。"
                })
            }
            "monitor" => {
                let name = string(&d["name"]).trim();
                if name.is_empty() || !truth(&d["id"]) || truth(&d["issue"]) {
                    return Value::Null;
                }
                let mut config = d["timing"].clone();
                config["plan_id"] = d["id"].clone();
                config["name"] = json!(name);
                config["follow_watchlists"] = d["follow"].clone();
                config["backfill"] = d["backfill"].clone();
                config["event_mode"] = d["eventMode"].clone();
                config["push_channel_ids"] = d["pushIds"].clone();
                let id = reserve(&mut self.monitor, config.clone(), &d["candidate"]);
                config["request_id"] = json!(id);
                config
            }
            "created" => {
                self.monitor = None;
                Value::Null
            }
            _ => Value::Null,
        }
    }
}

thread_local! {static PANEL:RefCell<Panel>=RefCell::default();}
#[no_mangle]
pub extern "C" fn scan_panel_input(len: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|p| {
        p.input.resize(len, 0);
        p.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn scan_panel_apply() -> *const u8 {
    PANEL.with_borrow_mut(|p| {
        let d = serde_json::from_slice(&p.input).unwrap_or(Value::Null);
        let result = p.apply(d);
        p.output.clear();
        serde_json::to_writer(&mut p.output, &result).unwrap();
        p.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn scan_panel_size() -> usize {
    PANEL.with_borrow(|p| p.output.len())
}
