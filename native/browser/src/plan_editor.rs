//! Draft recovery, quote requirements and reference snapshots used for save and autofill.
use crate::scan_panel::string;
use crate::{chart_feed::long_period, plan_autofill::merge};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn initial(input: &Value) -> Value {
    let plan = &input["plan"];
    let editing = !plan.is_null();
    let mut details = input["details"].clone();
    if editing && plan["details"].is_null() {
        details["entry"]["items"] = json!([]);
        details["exit"]["items"] = json!([]);
        details["entry_note"] = plan["trigger"].clone();
    }
    if !editing {
        if input["limitUp"] == true && input["market"] == "CN" {
            details["strategy"] = json!("limit_up");
            details["entry"]["items"] = json!([]);
            details["exit"]["items"] = json!([]);
        }
        if !input["last"].is_null() {
            details["risk"]["entry_price"] = input["last"].clone();
        }
    }
    let mut draft = json!({"symbol":input["symbol"],"period":input["period"],
        "side":plan["side"].as_str().unwrap_or("BUY"),"status":plan["status"].as_str().unwrap_or("draft"),
        "size":plan["size"].as_str().unwrap_or(""),"stop":input["stop"],"details":details});
    if !editing && !details["risk"]["entry_price"].is_null() {
        draft["autofilled"] = json!({"entry_price":details["risk"]["entry_price"]});
    }
    let cached = &input["cached"];
    let saved = &cached["value"];
    if cached["version"] == 1
        && cached["revision"] == plan["revision"].as_u64().unwrap_or(0)
        && saved["symbol"] == draft["symbol"]
        && (editing || saved["period"] == draft["period"])
        && saved["details"]["version"] == 1
    {
        return json!({"value":saved,"key":cached["request_id"],"restored":true});
    }
    json!({"value":draft,"restored":false})
}

fn quotes(input: &Value) -> Value {
    let details = &input["details"];
    let mut periods = BTreeSet::new();
    for period in [
        &input["period"],
        &input["reference"],
        &details["risk"]["defense_reference"]["period"],
    ] {
        if let Some(p) = period.as_str() {
            periods.insert(p);
        }
    }
    for k in ["entry", "exit"] {
        for item in details[k]["items"].as_array().into_iter().flatten() {
            if let Some(p) = item["period"].as_str() {
                periods.insert(p);
            }
        }
    }
    let context = &input["context"];
    let mut requests = Vec::new();
    for period in &periods {
        let reuse = input["refresh"] == 0
            && context["symbol"] == input["canonical"]
            && context["period"] == *period
            && context["available"] == true
            && context["mode"] == details["mode"];
        let mode = if long_period(period) {
            "regular"
        } else {
            details["mode"].as_str().unwrap_or("regular")
        };
        let refresh = if input["refresh"].as_u64().unwrap_or(0) > 0 {
            "&refresh=true"
        } else {
            ""
        };
        let url = format!(
            "/api/bars?symbol={}&period={period}&mode={mode}{refresh}",
            string(&input["encoded"])
        );
        requests.push(json!({"period":period,"mode":mode,"reuse":reuse,"url":url}));
    }
    let periods = periods.into_iter().collect::<Vec<_>>().join(",");
    let key = [
        string(&input["canonical"]),
        string(&input["period"]),
        string(&details["mode"]),
        &periods,
    ]
    .join(":");
    json!({"requests":requests,"periods":periods,"key":key})
}

fn snapshot(input: &Value) -> Value {
    let mut details = input["details"].clone();
    let mut levels = merge(&input["defaults"], &details["levels"]);
    let auto = details["structure_mode"] == "auto";
    let labels = input["labels"].as_object();
    let structure = input["structure"].as_array().into_iter().flatten();
    if auto {
        for (key, label) in labels.into_iter().flatten() {
            levels[key] = structure
                .clone()
                .find(|r| r["label"] == *label)
                .map(|r| r["price"].clone())
                .unwrap_or_default();
        }
    }
    let mut refs = Vec::new();
    for row in input["references"].as_array().into_iter().flatten() {
        let mut row = row.clone();
        if let Some(obj) = row.as_object_mut() {
            obj.remove("condition");
        }
        refs.push(row);
    }
    let same = input["prior"]["symbol"] == input["canonical"]
        && input["prior"]["period"] == input["period"]
        && input["prior"]["mode"] == details["mode"];
    if details["strategy"] != "limit_up" && refs.is_empty() && same {
        for row in details["references"].as_array().into_iter().flatten() {
            if row["period"] == input["reference"]
                && !labels.is_some_and(|map| map.values().any(|v| *v == row["label"]))
            {
                refs.push(row.clone());
            }
        }
    }
    if auto {
        refs.extend(structure.cloned());
    }
    details["references"] = json!(refs);
    details["levels"] = levels;
    details
}

fn guidance(input: &Value) -> Value {
    let market = if input["market"] == "CN" {
        "A 股"
    } else {
        "美股"
    };
    let symbol = input["symbol"].as_str().unwrap_or("");
    let hint = match input["strategy"].as_str() {
        Some("limit_up") => {
            "这是打板计划，保留空指标列表，围绕首封、回封和炸板描述观察条件。".into()
        }
        Some("indicator") => String::new(),
        _ => format!(
            "入场方式为「{}」，用文字记录待确认的触发条件，保留空的入场指标列表。",
            input["label"].as_str().unwrap_or("")
        ),
    };
    json!(format!("请帮我完善{market} {symbol} 的交易计划，保留我已写的理由，补充入场、出场和风险考虑。{hint}请返回 JSON 草稿，字段沿用下面的 details、size、stop，供我粘贴到交易计划编辑器。数值与指标来源请写在 notes 中。"))
}

fn storage_key(d: &Value) -> Value {
    let id = string(&d["id"]);
    let suffix = if id.is_empty() {
        format!(
            "{}:{}{}",
            string(&d["symbol"]),
            string(&d["period"]),
            if d["limitUp"] == true {
                ":limit-up"
            } else {
                ""
            }
        )
    } else {
        id.to_owned()
    };
    json!(format!(
        "market-plan-draft-v1:{}:{suffix}",
        string(&d["market"])
    ))
}

fn cache(d: &Value) -> Value {
    json!({"version":1,"revision":d["revision"].as_u64().unwrap_or(0),"request_id":d["id"],"value":d["draft"]})
}

fn quote_state(d: &Value) -> Value {
    let matches = d["key"] == d["current"];
    let loading = d["loading"] == true || !matches;
    let available = matches && d["count"].as_u64().unwrap_or(0) > 0;
    let auto = d["auto"] == true || d["following"] == true;
    let can_fill = !loading && !string(&d["symbol"]).is_empty();
    json!({"hasBars":available,"canFill":can_fill,"canSave":!auto||!loading,
        "lastClose":if available&&can_fill&&d["issue"].is_null(){d["last"].clone()}else{Value::Null}})
}

fn defense(d: &Value) -> Value {
    let mut risk = d["risk"].clone();
    risk["defense_reference"] = d["track"].clone();
    risk["defense_source"] = match string(&d["kind"]) {
        "manual" => json!("手动填写"),
        "fixed" => json!("固定价"),
        _ => d["label"].clone(),
    };
    let price = if d["kind"] == "fixed" && d["price"].is_null() {
        &d["previous"]
    } else {
        &d["price"]
    };
    json!({"risk":risk,"stop":price})
}

// Each mounted editor owns an isolated WASM instance. Reserve a request
// synchronously, before React has committed the disabled state of the form.
#[derive(Default)]
struct Operations {
    serial: u64,
    active: Option<u64>,
}
thread_local! {static OPERATIONS:std::cell::RefCell<Operations>=std::cell::RefCell::default();}

impl Operations {
    fn event(&mut self, d: &Value) -> Value {
        let current = self.active.is_some() && self.active == d["token"].as_u64();
        match string(&d["event"]) {
            "cancel" => {
                self.active = None;
                Value::Null
            }
            "current" => json!(current),
            "finish" => {
                if current {
                    self.active = None;
                }
                json!(current)
            }
            "begin" if self.active.is_none() => {
                let mut request = match string(&d["kind"]) {
                    "save" if d["canSave"] == true => {
                        // Never rebase a dirty draft onto a newer server revision.
                        if d["revision"] != d["currentRevision"] {
                            return json!({"error":"此计划已有新版本，请先复制当前草稿，再重新打开计划核对。"});
                        }
                        match d["planId"].as_str() {
                            Some(id) => json!({"path":format!("plans/{id}"),"method":"PUT"}),
                            None => json!({"path":"plans","method":"POST"}),
                        }
                    }
                    "fill" if d["canFill"] == true => {
                        json!({"path":"autofill","method":"POST","deadlineMs":225000})
                    }
                    _ => return Value::Null,
                };
                self.serial += 1;
                self.active = Some(self.serial);
                request["token"] = json!(self.serial);
                request
            }
            _ => Value::Null,
        }
    }
}

fn fill_request(d: &Value) -> Value {
    let draft = &d["draft"];
    json!({"request_id":d["id"],"symbol":d["canonical"],"period":draft["period"],
        "side":draft["side"],"size":draft["size"],"stop":d["stop"],"details":d["snapshot"],
        "last_close":d["lastClose"]})
}

pub fn dispatch(action: &str, input: &Value) -> Value {
    match action {
        "operation" => OPERATIONS.with_borrow_mut(|ops| ops.event(input)),
        "fill_request" => fill_request(input),
        "storage_key" => storage_key(input),
        "cache" => cache(input),
        "clear_cache" => json!(input["stored"] == cache(input)),
        "quote_state" => quote_state(input),
        "defense" => defense(input),
        "initial" => initial(input),
        "quotes" => quotes(input),
        "snapshot" => snapshot(input),
        "guidance" => guidance(input),
        "clear" => {
            let mut details = input["blank"].clone();
            if let Some(strategy) = input.get("strategy") {
                details["strategy"] = strategy.clone();
            } else if let Some(o) = details.as_object_mut() {
                o.remove("strategy");
            }
            details["structure_mode"] = json!("manual");
            details["entry"]["items"] = json!([]);
            details["exit"]["items"] = json!([]);
            json!({"details":details,"stop":null,"size":""})
        }
        _ => Value::Null,
    }
}
