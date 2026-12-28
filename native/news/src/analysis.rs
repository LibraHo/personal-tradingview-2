//! Bounded read-only reviews. Only cached headlines and versioned active plans
//! are admitted here. A slow model never holds the quote or news bridge.
use crate::{bridge::Bridge, monitor::Monitor, schedule::now};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
const PROMPT: &str = include_str!("../review-prompt.txt");
const NEWS_PROMPT: &str = include_str!("../news-prompt.txt");
const VERSION: u32 = 1;

fn plan_key(p: &Value) -> Value {
    json!({"symbol":p["symbol"],"updated_at":p["updated_at"],"period":p["period"],"side":p["side"]})
}
fn sources(e: &Value) -> Vec<Value> {
    if let Some(info) = e["financials"].as_object() {
        return vec![json!({"index":1,"source":"OpenD 财报日历","figures":info})];
    }
    e["links"]
        .as_array()
        .into_iter()
        .flatten()
        .take(6)
        .enumerate()
        .map(|(i, v)| json!({"index":i+1,"source":v["source"],"headline":v["title"]}))
        .collect()
}
fn event_key(e: &Value) -> Value {
    json!({"symbol":e["symbol"],"day":e["day"],"kind":e["kind"],"title":e["title"],"sources":sources(e)})
}
fn events_for<'a>(data: &'a Value, plan: &'a Value) -> impl Iterator<Item = &'a Value> {
    plan["events"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(plan["upcoming"].as_array().into_iter().flatten())
        .filter_map(|v| data["events"].get(v.as_u64()? as usize))
}
pub fn attach(data: &mut Value, cache: &Value) {
    for r in cache["analyses"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["schema"] == VERSION && r["plan"]["scope"] == "news")
    {
        if let Some(e) = data["events"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|e| same_story(e, &r["event"]))
        {
            e["interpretation"] = json!({"at":r["at"],"provider":r["provider"],"agent":r["agent"],"result":r["result"]});
        }
    }
    let mut joined = vec![];
    for p in data["checks"].as_array().unwrap() {
        let plan = plan_key(p);
        for e in events_for(data, p) {
            let event = event_key(e);
            if let Some(row) = cache["analyses"]
                .as_array()
                .into_iter()
                .flatten()
                .rev()
                .find(|r| r["schema"] == VERSION && r["plan"] == plan && r["event"] == event)
            {
                joined.push((e["id"].as_u64().unwrap() as usize,json!({"plan":plan,"at":row["at"],"provider":row["provider"],"agent":row["agent"],"result":row["result"]})));
            }
        }
    }
    for (i, a) in joined {
        let e = &mut data["events"][i];
        if e["insights"].is_null() {
            e["insights"] = json!([])
        }
        e["insights"].as_array_mut().unwrap().push(a);
    }
}
#[derive(Default)]
struct State {
    auto: bool,
    batch: bool,
    manual: Option<Value>,
    running: Option<String>,
    error: Option<&'static str>,
    calls: VecDeque<i64>,
    total: usize,
    items: usize,
    checked_revision: Option<i64>,
    run_started: i64,
}
#[derive(Default)]
pub struct Reviews {
    state: Mutex<State>,
}
struct Batch {
    plan: Value,
    events: Vec<Value>,
}
impl Batch {
    fn build(data: &Value, only: Option<&Value>) -> Option<Self> {
        if let Some(key) = only.and_then(|o| o.get("news_key")) {
            let e = data["events"]
                .as_array()?
                .iter()
                .find(|e| same_story(e, key))?;
            if !e["interpretation"].is_null() || sources(e).is_empty() {
                return None;
            }
            return Some(Self {
                plan: json!({"scope":"news","symbol":e["symbol"]}),
                events: vec![e.clone()],
            });
        }
        let today =
            chrono::NaiveDate::parse_from_str(&data["as_of"].as_str()?[..10], "%Y-%m-%d").ok()?;
        let since = (today - chrono::Days::new(6)).to_string();
        for p in data["checks"].as_array()? {
            let plan = plan_key(p);
            let events = events_for(data, p)
                .filter(|e| {
                    let eligible = if let Some(key) = only {
                        event_key(e) == *key
                    } else {
                        e["day"].as_str().unwrap_or_default() >= since.as_str()
                    };
                    eligible
                        && !sources(e).is_empty()
                        && !e["insights"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|row| row["plan"] == plan)
                })
                .take(6)
                .cloned()
                .collect::<Vec<_>>();
            if !events.is_empty() {
                return Some(Self { plan, events });
            }
        }
        None
    }
    fn request(&self) -> Value {
        let events = self
            .events
            .iter()
            .map(|e| {
                json!({"id":e["id"],"symbol":e["symbol"],"name":e["name"],"date":e["day"],
            "category":e["kind"],"match":e["relation"],"sources":sources(e)})
            })
            .collect::<Vec<_>>();
        let prompt = if self.plan["scope"] == "news" {
            NEWS_PROMPT
        } else {
            PROMPT
        };
        json!({"type":"ANALYZE","plan":self.plan,"events":events,"prompt":prompt})
    }
    fn verify(&self, reply: &Value) -> Result<Vec<Value>, &'static str> {
        let invalid = "invalid_model_output";
        let rows = reply["items"].as_array().ok_or(invalid)?;
        if rows.len() != self.events.len() {
            return Err(invalid);
        }
        let mut values = Vec::new();
        let single = self.plan["scope"] == "news";
        for e in &self.events {
            let v = rows.iter().find(|r| r["id"] == e["id"]).ok_or(invalid)?;
            if !matches!(
                v["tone"].as_str(),
                Some("偏利多" | "偏利空" | "多空并存" | "中性" | "待确认")
            ) || !single
                && !matches!(
                    v["status"].as_str(),
                    Some("逻辑增强" | "逻辑维持" | "需要复核" | "重大风险" | "待确认")
                )
            {
                return Err(invalid);
            }
            let source = v["source"].as_u64().ok_or(invalid)? as usize;
            if source == 0 || source > sources(e).len() {
                return Err(invalid);
            }
            for field in ["impact", "comparison", "verify"] {
                if single && field == "comparison" {
                    continue;
                }
                let s = v[field].as_str().ok_or(invalid)?.trim();
                if s.is_empty()
                    || s.chars().count() > 180
                    || s.chars().any(char::is_control)
                    || [
                        "<",
                        ">",
                        "http://",
                        "https://",
                        "立即卖出",
                        "立即买入",
                        "建议买入",
                        "建议卖出",
                        "自动执行交易",
                        "保证收益",
                    ]
                    .iter()
                    .any(|w| s.contains(w))
                {
                    return Err(invalid);
                }
            }
            let mut result =
                json!({"tone":v["tone"],"impact":v["impact"],"verify":v["verify"],"source":source});
            if !single {
                result["status"] = v["status"].clone();
                result["comparison"] = v["comparison"].clone();
            }
            values.push(json!({"schema":VERSION,"plan":self.plan,"event":event_key(e),"at":reply["at"],"provider":reply["provider"],"agent":reply["agent"],"result":result}));
        }
        Ok(values)
    }
}

impl Reviews {
    pub fn status(&self, data: &Value) -> Value {
        let state = self.state.lock().unwrap();
        let cached = data["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["insights"].as_array())
            .map(Vec::len)
            .sum::<usize>();
        json!({"auto":state.auto,"batch":state.batch,"running":state.running,"queued":state.manual.is_some(),
            "calls":state.total,"written":state.items,"cached":cached,"interpreted":data["events"].as_array().unwrap().iter().filter(|e|!e["interpretation"].is_null()).count(),"error":state.error,"revision":data["revision"],
            "run_started":state.run_started,"channel":"OpenClaw · invest"})
    }
    pub fn control(
        &self,
        command: &str,
        id: Option<usize>,
        rev: Option<i64>,
        data: &Value,
    ) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        if command == "pause" {
            s.auto = false;
            s.batch = false;
            s.manual = None;
            return Ok(());
        }
        if s.running.is_some() || s.manual.is_some() {
            return Err("busy");
        }
        match command {
            "start" => s.auto = true,
            "batch" => s.batch = true,
            "event" | "news" => {
                if data["revision"].as_i64().unwrap_or(0) != rev.ok_or("stale_snapshot")? {
                    return Err("stale_snapshot");
                }
                let event = data["events"]
                    .get(id.ok_or("missing_id")?)
                    .ok_or("missing_id")?;
                let key = if command == "news" {
                    json!({"news_key":event_key(event)})
                } else {
                    event_key(event)
                };
                if Batch::build(data, Some(&key)).is_none() {
                    if (command == "news" && !event["interpretation"].is_null())
                        || (command == "event"
                            && event["insights"].as_array().is_some_and(|v| !v.is_empty()))
                    {
                        return Ok(());
                    }
                    return Err("not_eligible");
                }
                s.manual = Some(key);
            }
            _ => return Err("invalid_operation"),
        }
        s.error = None;
        s.checked_revision = None;
        Ok(())
    }
    fn take(&self, data: &Value) -> Option<Batch> {
        let mut s = self.state.lock().unwrap();
        if !s.auto && !s.batch && s.manual.is_none() {
            return None;
        }
        let revision = data["revision"].as_i64().unwrap_or(0);
        if s.checked_revision == Some(revision) {
            return None;
        }
        let t = now();
        s.calls.retain(|at| *at > t - 600_000);
        let job = Batch::build(data, s.manual.as_ref());
        if job.is_some() && s.calls.len() >= 8 {
            s.error = Some("budget");
            s.batch = false;
            s.auto = false;
            s.manual = None;
            return None;
        }
        if let Some(b) = job.as_ref() {
            s.running = Some(b.plan["symbol"].as_str().unwrap().to_owned());
            s.total += 1;
            s.calls.push_back(t);
            s.run_started = t;
        } else {
            let manual = s.manual.take().is_some();
            if !manual || (!s.auto && !s.batch) {
                s.batch = false;
                s.checked_revision = Some(revision);
            }
        }
        job
    }
    pub fn start(app: &Arc<Monitor>) {
        let app = app.clone();
        std::thread::spawn(move || {
            let mut bridge = Bridge::default();
            loop {
                std::thread::sleep(Duration::from_millis(650));
                let Some(job) = app.ai.take(&app.view().data) else {
                    continue;
                };
                let result = bridge
                    .call(&job.request())
                    .and_then(|r| job.verify(&r))
                    .and_then(|rows| app.store_reviews(&rows).map(|_| rows.len()));
                let mut s = app.ai.state.lock().unwrap();
                s.running = None;
                match result {
                    Ok(n) => {
                        s.items += n;
                        s.error = None;
                    }
                    Err(msg) => {
                        s.error = Some(msg);
                        s.auto = false;
                        s.batch = false;
                        s.manual = None;
                        bridge.close();
                    }
                }
            }
        });
    }
}
pub fn query(data: &Value, symbol: &str) -> Value {
    let rows = data["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| symbol.is_empty() || e["symbol"] == symbol)
        .flat_map(|e| {
            e["insights"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |a| {
                    json!(
          {"id":e["id"],"symbol":e["symbol"],"day":e["day"],"title":e["title"],"plan":a["plan"],
           "provider":a["provider"],"agent":a["agent"],"at":a["at"],"result":a["result"],
           "evidence":sources(e).get(a["result"]["source"].as_u64().unwrap_or(1) as usize-1)})
                })
        })
        .collect::<Vec<_>>();
    json!({"as_of":data["as_of"],"revision":data["revision"],"total":rows.len(),"rows":rows})
}
fn same_story(e: &Value, key: &Value) -> bool {
    e["symbol"] == key["symbol"]
        && e["day"] == key["day"]
        && e["title"] == key["title"]
        && event_key(e) == *key
}
pub fn interpretations(data: &Value, symbol: &str) -> Value {
    let rows=data["events"].as_array().unwrap().iter().filter(|e|symbol.is_empty()||e["symbol"]==symbol).filter_map(|e|{
        let a=e.get("interpretation")?;
        let index=a["result"]["source"].as_u64()?.checked_sub(1)? as usize;
        Some(json!({"id":e["id"],"symbol":e["symbol"],"day":e["day"],"title":e["title"],"provider":a["provider"],"agent":a["agent"],"at":a["at"],"result":a["result"],"evidence":sources(e).get(index)}))
    }).collect::<Vec<_>>();
    json!({"as_of":data["as_of"],"revision":data["revision"],"total":rows.len(),"rows":rows})
}
pub fn current(data: &Value, row: &Value) -> bool {
    if row["plan"]["scope"] == "news" {
        return data["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| same_story(e, &row["event"]));
    }
    data["checks"].as_array().unwrap().iter().any(|p| {
        plan_key(p) == row["plan"] && events_for(data, p).any(|e| event_key(e) == row["event"])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "revision":10,"as_of":"2026-12-28T13:15:00+08:00",
            "events":[{"id":0,"symbol":"SH.600584","day":"2026-12-25","kind":"NEWS","title":"公告",
              "links":[{"source":"A","title":"标题","url":"https://test.invalid"}],
              "moves":{"1":7.2},"review":"示例"}],
            "checks":[{"symbol":"SH.600584","side":"SELL","period":"5m","updated_at":"2026-12-23T10:00:00+08:00",
                "events":[0],"upcoming":[]}]
        })
    }
    fn reply() -> Value {
        json!({"items":[{"id":0,"source":1,"status":"需要复核","tone":"待确认",
            "impact":"影响尚待核实","comparison":"缺少确认数据","verify":"查看公告"}]})
    }
    #[test]
    fn evidence_excludes_later_returns_and_sample_interpretations() {
        let d = sample();
        let batch = Batch::build(&d, None).unwrap();
        let req = batch.request();
        let event = &req["events"][0];
        for field in ["moves", "review", "insights", "url"] {
            assert!(event.get(field).is_none());
        }
        assert!(event["sources"][0].get("url").is_none());
        assert_eq!(event["sources"][0]["headline"], "标题");
    }
    #[test]
    fn rejects_unmatched_source_unknown_status_and_links() {
        let job = Batch::build(&sample(), None).unwrap();
        assert!(job.verify(&reply()).is_ok());
        for (key, val) in [
            ("source", json!(0)),
            ("source", json!(2)),
            ("id", json!(1)),
            ("tone", json!("确定")),
            ("status", json!("已成交")),
            ("verify", json!("<script>")),
            ("comparison", json!("https://test.invalid")),
            ("impact", json!("立即卖出")),
        ] {
            let mut invalid = reply();
            invalid["items"][0][key] = val;
            assert!(job.verify(&invalid).is_err());
        }
    }
    #[test]
    fn cache_follows_evidence_not_snapshot_ids() {
        let mut d = sample();
        let row = Batch::build(&d, None)
            .unwrap()
            .verify(&reply())
            .unwrap()
            .remove(0);
        assert!(current(&d, &row));
        let cache = json!({"analyses":[row]});
        for path in [
            "/events/0/links/0/title",
            "/checks/0/updated_at",
            "/checks/0/period",
        ] {
            let mut changed = d.clone();
            *changed.pointer_mut(path).unwrap() = json!("changed");
            assert!(!current(&changed, &row));
            attach(&mut changed, &cache);
            assert!(Batch::build(&changed, None).is_some());
        }
        d["events"][0]["id"] = json!(1);
        d["events"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"id":0}));
        d["checks"][0]["events"] = json!([1]);
        attach(&mut d, &cache);
        assert!(Batch::build(&d, None).is_none());
        assert_eq!(query(&d, "SH.600584")["rows"][0]["id"], 1);
        assert_eq!(query(&d, "SZ.000001")["total"], 0);
    }
    #[test]
    fn batch_time_window_and_manual_review() {
        let mut d = sample();
        d["events"][0]["day"] = json!("2026-12-21");
        let k = event_key(&d["events"][0]);
        assert!(Batch::build(&d, None).is_none());
        assert!(Batch::build(&d, Some(&k)).is_some());
        d["events"][0]["day"] = json!("2026-12-22");
        assert!(Batch::build(&d, None).is_some());
        d["events"][0]["links"] = json!([]);
        assert!(Batch::build(&d, None).is_none());
    }
    #[test]
    fn automatic_queue_only_reacts_to_new_evidence_and_respects_pause() {
        let ai = Reviews::default();
        let mut d = sample();
        assert!(ai.take(&d).is_none());
        assert_eq!(
            ai.control("event", Some(0), Some(9), &d),
            Err("stale_snapshot")
        );
        let rows = Batch::build(&d, None).unwrap().verify(&reply()).unwrap();
        attach(&mut d, &json!({"analyses":rows}));
        ai.control("start", None, None, &d).unwrap();
        assert!(ai.take(&d).is_none());
        assert!(ai.take(&d).is_none());
        let mut next = sample();
        next["revision"] = json!(11);
        next["events"][0]["links"][0]["title"] = json!("新证据");
        assert!(ai.take(&next).is_some());
        assert_eq!(ai.status(&next)["calls"], 1);
        ai.control("pause", None, None, &next).unwrap();
        assert!(ai.take(&next).is_none());
    }
    #[test]
    fn single_news_requires_explicit_selection_and_never_loads_a_plan() {
        let ai = Reviews::default();
        let mut d = sample();
        d["checks"] = json!([]);
        assert!(Batch::build(&d, None).is_none());
        ai.control("news", Some(0), Some(10), &d).unwrap();
        let batch = ai.take(&d).unwrap();
        assert_eq!(batch.request()["prompt"], NEWS_PROMPT);
        assert_eq!(batch.plan, json!({"scope":"news","symbol":"SH.600584"}));
        let rows = batch.verify(&reply()).unwrap();
        assert!(current(&d, &rows[0]));
        assert!(rows[0]["result"].get("comparison").is_none());
        attach(&mut d, &json!({"analyses":rows}));
        assert_eq!(query(&d, "")["total"], 0);
        assert_eq!(interpretations(&d, "")["total"], 1);
        assert!(Batch::build(&d, Some(&json!({"news_key":event_key(&d["events"][0])}))).is_none());
        d["events"][0]["links"][0]["title"] = json!("报道更正");
        assert!(!current(&d, &rows[0]));
    }
    #[test]
    fn budget_only_blocks_real_calls() {
        let ai = Reviews::default();
        let mut d = sample();
        ai.state.lock().unwrap().calls = VecDeque::from(vec![now(); 8]);
        ai.control("start", None, None, &d).unwrap();
        d["checks"][0]["events"] = json!([]);
        assert!(ai.take(&d).is_none());
        assert!(ai.status(&d)["error"].is_null());
        d = sample();
        d["revision"] = json!(11);
        assert!(ai.take(&d).is_none());
        assert_eq!(ai.status(&d)["error"], "budget");
        assert_eq!(ai.status(&d)["auto"], false);
    }
}
