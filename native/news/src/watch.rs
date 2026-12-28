//! Incremental inputs for the existing scanner. Never request prices, news or a model here.
use crate::schedule::{local, now, pool};
use chrono::{Days, NaiveDate};
use pyo3::{exceptions::PyRuntimeError, prelude::*};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

type Seen = BTreeMap<String, u8>;
fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn changes(data: &Value, mut seen: Seen, baseline: bool, today: NaiveDate) -> (Seen, Vec<Value>) {
    let min = (today - Days::new(6)).to_string();
    let max = (today + Days::new(3)).to_string();
    let date = today.to_string();
    seen.retain(|key, _| key >= &min);
    let coverage = pool(data);
    let mut plans = HashMap::<u64, u8>::new();
    for check in data["checks"].as_array().into_iter().flatten() {
        for (field, level) in [("events", 2), ("upcoming", 2), ("risk", 3)] {
            for id in check[field]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
            {
                let current = plans.entry(id).or_default();
                *current = (*current).max(level);
            }
        }
    }
    let mut out = Vec::new();
    // Snapshot indices change on every sort. A story shared by several plans gets one signal.
    for e in data["events"].as_array().into_iter().flatten().rev() {
        let code = text(e, "symbol");
        let day = text(e, "day");
        if e["important"] != true
            || !(code.starts_with("SH.") || code.starts_with("SZ."))
            || day < min.as_str()
            || day > max.as_str()
            || text(e, "title").is_empty()
        {
            continue;
        }
        let mut level = e["id"]
            .as_u64()
            .and_then(|id| plans.get(&id).copied())
            .unwrap_or(0);
        if level == 0 {
            if !coverage.contains_key(code) || day > date.as_str() {
                continue;
            }
            level = 1;
        } else {
            for insight in e["insights"].as_array().into_iter().flatten() {
                if insight["result"]["status"] == "重大风险" {
                    level = 4;
                }
            }
        }
        let headline = text(e, "title").split_whitespace().collect::<String>();
        let key = format!("{day}/{code}/{headline}");
        let prior = seen.entry(key).or_default();
        if *prior >= level {
            continue;
        }
        let upgrade = *prior > 0;
        *prior = level;
        if baseline {
            continue;
        }
        let label = match level {
            4 => "计划重大风险 · AI 复核",
            3 => "计划风险待核实",
            2 if day > date.as_str() => "计划财报临近",
            2 => "计划需要复核",
            _ => "重要新闻",
        };
        let title = text(e, "title")
            .chars()
            .filter(|c| !c.is_control())
            .take(180)
            .collect::<String>();
        out.push(
            json!({"symbol":code,"name":e["name"],"news_day":day,"news_title":title,
            "news_level":level,"news_label":label,"news_upgrade":upgrade,
            "monitor_name":format!("{label} · {title}")}),
        );
    }
    (seen, out)
}

// A cheap revision check avoids parsing the checkpoint or walking cached articles on idle ticks.
#[pyfunction]
pub fn news_watch(
    py: Python<'_>,
    revision: &str,
    checkpoint: &str,
    baseline: bool,
) -> PyResult<Option<String>> {
    py.allow_threads(|| {
        let app = crate::service()
            .as_ref()
            .map_err(|_| PyRuntimeError::new_err("新闻缓存暂不可用"))?;
        let view = app.view();
        let today = local(now()).date_naive();
        let next = format!("{today}/{}", view.data["revision"]);
        if !baseline && next == revision {
            return Ok(None);
        }
        let state: Seen = serde_json::from_str(checkpoint)
            .map_err(|_| PyRuntimeError::new_err("新闻监控进度无效"))?;
        let (seen, hits) = changes(&view.data, state, baseline, today);
        Ok(Some(
            json!({"revision":next,"seen":seen,"hits":hits}).to_string(),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"groups":[{"symbols":["SH.600000"]}],"names":{"SH.600000":"浦发银行"},
         "desk":{"plans":[]},"checks":[], "events":[{"day":"2026-12-28","symbol":"SH.600000","title":"重要 公告","id":7,"important":true}]})
    }
    fn run(v: &Value, s: Seen, b: bool) -> (Seen, Vec<Value>) {
        changes(v, s, b, NaiveDate::from_ymd_opt(2026, 12, 28).unwrap())
    }
    #[test]
    fn initial_cache_reordering_and_pause_are_silent() {
        let mut d = sample();
        let (s, a) = run(&d, Seen::new(), true);
        assert!(a.is_empty());
        d["events"][0]["id"] = json!(88);
        d["events"][0]["title"] = json!("重要公告");
        let (s, a) = run(&d, s, false);
        assert!(a.is_empty());
        d["events"][0]["title"] = json!("新增公告");
        let (s, a) = run(&d, s, true);
        assert!(a.is_empty());
        assert!(run(&d, s, false).1.is_empty());
    }
    #[test]
    fn merge_plans_and_only_emit_upgrades() {
        let mut d = sample();
        let (s, a) = run(&d, Seen::new(), false);
        assert_eq!(a.len(), 1);
        d["checks"] = json!([{"events":[7]},{"risk":[7],"events":[7]}]);
        let (s, a) = run(&d, s, false);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0]["news_level"], 3);
        assert_eq!(a[0]["news_upgrade"], true);
        d["events"][0]["insights"] = json!([{"result":{"status":"重大风险"}}]);
        let (s, a) = run(&d, s, false);
        assert_eq!(a[0]["news_level"], 4);
        assert!(run(&d, s.clone(), false).1.is_empty());
        d["events"][0]["insights"] = json!([]);
        assert!(run(&d, s, false).1.is_empty());
    }
    #[test]
    fn filter_unrelated_old_and_future_stories() {
        let mut d = sample();
        for (key, value) in [
            ("symbol", json!("SZ.000001")),
            ("day", json!("2026-12-21")),
            ("important", json!(false)),
            ("day", json!("2026-12-30")),
        ] {
            let mut v = d.clone();
            v["events"][0][key] = value;
            assert!(run(&v, Seen::new(), false).1.is_empty());
        }
        d["events"][0]["day"] = json!("2026-12-30");
        d["checks"] = json!([{"upcoming":[7]}]);
        assert_eq!(
            run(&d, Seen::new(), false).1[0]["news_label"],
            "计划财报临近"
        );
    }
}
