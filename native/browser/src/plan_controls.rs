//! Condition controls, patches and drawing choices for the trading-plan editor.
use crate::{
    analytics_view::number,
    plan_autofill::merge,
    plan_draft::plan_anchors,
    scan_panel::{items, string},
};
use indexmap::IndexMap;
use serde_json::{json, Value};

const MAX_CONDITIONS: usize = 12;

fn controls(d: &Value) -> Value {
    let conditions = items(&d["group"]["items"]);
    let rows=conditions.iter().enumerate().map(|(i,c)|{
        let source=string(&c["source"]);
        let trend=source=="TREND";
        let signals=if source=="CHANLUN" {
            let labels = ["一买","二买","类二买","三买","一卖","二卖","类二卖","三卖"];
            json!(crate::scanner_editor::CHAN_LINES.iter().zip(labels.iter().cycle())
                .map(|(code,label)| (code, if code.ends_with("_LOCKED") {
                    format!("{label} · 收盘锁定")
                } else { format!("{label} · 候选") })).collect::<Vec<_>>())
        } else { json!(match source{
            "SIXPULSE"=>[("reds","红数至少"),("greens","绿数至少")],
            "MACD"=>[("bullish","DIF ≥ DEA"),("bearish","DIF ≤ DEA")],
            "TREND"=>[("above","突破趋势线"),("below","跌破趋势线")],
            "RSI"|"PRICE"=>[("above","大于等于"),("below","小于等于")],
            _=>[("above","站上"),("below","跌破")],
        }) };
        let parameters=match source{
            "PRICE"|"TREND"|"CHANLUN"=>"none",
            "SIXPULSE"=>"pulse",
            "BBI"=>"periods",
            "VWAP"=>"reset",
            _=>"numbers",
        };
        let threshold=match source{
            "RSI"=>json!({"min":0.01,"max":99.99}),
            "PRICE"=>json!({"min":0.00000001}),
            _=>Value::Null,
        };
        let e=&d["estimates"][string(&c["id"])];
        let met=e["met"].as_bool();
        let status=match met{
            Some(true)=>"当前试算满足",
            Some(false)=>"当前试算未满足",
            None if e.is_null()=>"等待行情",
            _=>string(&e["note"]),
        };
        let fields=items(&d["keys"][i]).iter().map(|v|{
            let key=string(v);
            let label=match key{"period"=>"周期","stddev"=>"标准差倍数","fast"=>"快线","slow"=>"慢线","signal"=>"信号",_=>key};
            let (min,step)=if key=="stddev"{(0.01,"any")}else{(1.,"1")};
            json!({"key":key,"label":label,"min":min,"max":2000,"step":step})
        }).collect::<Vec<_>>();
        json!({"signals":signals,"parameters":parameters,"threshold":threshold,"trend":trend,
            "band":source=="BOLL","fields":fields,"status":status,"name":format!("{}条件 {}",string(&d["label"]),i+1),
            "hint":trend&&met.is_some()&&c["confirmation"]=="close",
            "note":if met.is_some()&&e["price"].is_null(){string(&e["note"])}else{""}})
    }).collect::<Vec<_>>();
    json!({"rows":rows,"full":conditions.len()>=MAX_CONDITIONS,
        "priceAction":if d["exit"]==true{"设为防守位"}else{"设为入场参考"},
        "add":if string(&d["label"]).contains("入场"){"添加入场条件"}else{"添加出场条件"}})
}

fn change(d: &Value) -> Value {
    let mut group = d["group"].clone();
    if let Some(join @ ("all" | "any")) = d["join"].as_str() {
        group["join"] = json!(join);
    }
    let Some(rows) = group["items"].as_array_mut() else {
        return group;
    };
    if let Some(item) = d["add"].as_object() {
        if rows.len() < MAX_CONDITIONS {
            rows.push(Value::Object(item.clone()));
        }
    } else if let Some(id) = d["id"].as_str() {
        if d["remove"] == true {
            rows.retain(|v| v["id"] != id);
        } else if let Some(item) = rows.iter_mut().find(|v| v["id"] == id) {
            let patch = &d["patch"];
            let reset = item["source"] == "TREND"
                && patch.get("source").is_none()
                && patch.get("period").is_some()
                && patch["period"] != item["period"];
            *item = merge(item, patch);
            item["id"] = json!(id);
            if reset {
                item["params"] = json!({});
            }
        }
    }
    group
}

fn trend(p: &Value) -> Option<(String, Value)> {
    let keys = ["time1", "price1", "time2", "price2"];
    let [t1, p1, t2, p2] = keys.map(|k| p[k].as_f64().unwrap_or(f64::NAN));
    if !plan_anchors(p.as_object()?.len(), t1, p1, t2, p2) {
        return None;
    }
    let key = [t1, p1, t2, p2].map(|v| number(v, -1)).join("/");
    Some((key, p.clone()))
}

fn trends(d: &Value) -> Value {
    let mut options = IndexMap::new();
    for points in items(&d["lines"]) {
        let mut points = items(points).iter().collect::<Vec<_>>();
        points.sort_by(|a, b| {
            a["time"]
                .as_f64()
                .unwrap_or(0.)
                .total_cmp(&b["time"].as_f64().unwrap_or(0.))
        });
        if let [a, b, ..] = points.as_slice() {
            let params = json!({"time1":a["time"],"price1":a["price"],"time2":b["time"],"price2":b["price"]});
            if let Some((id, p)) = trend(&params) {
                options.insert(id, p);
            }
        }
    }
    // A saved plan owns its anchors even if the drawing was later removed.
    let mut selected = String::new();
    if let Some((id, p)) = trend(&d["params"]) {
        selected = id.clone();
        options.insert(id, p);
    }
    let hint = if options.is_empty() {
        "请先在此标的的图表上画一条趋势线，然后刷新。"
    } else {
        "保存两点并向右延伸，按前后两根 K 线的价格判断穿越。"
    };
    json!({"options":options.into_iter().collect::<Vec<_>>(),"selected":selected,"hint":hint,
        "zone":if d["market"]=="CN"{"Asia/Shanghai"}else{"America/New_York"}})
}

pub fn dispatch(action: &str, d: &Value) -> Value {
    match action {
        "condition_controls" => controls(d),
        "condition_change" => change(d),
        "condition_periods" => {
            let values = items(&d["values"]);
            if (1..=12).contains(&values.len())
                && values.iter().all(|v| matches!(v.as_u64(), Some(1..=2000)))
            {
                json!({"periods":values})
            } else {
                Value::Null
            }
        }
        "trend_choices" => trends(d),
        _ => Value::Null,
    }
}
