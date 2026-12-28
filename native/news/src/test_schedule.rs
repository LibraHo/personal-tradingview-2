use crate::{monitor, schedule::*};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
fn t(day: &str) -> i64 {
    parse_time(&json!(format!("2026-12-{day}+08:00")))
}
#[test]
fn reserved_slots_and_sliding_limit() {
    let mut g = Gate::default();
    for n in 0..7 {
        let x = n * 4600;
        assert!(g.reserve(x, "NEWS", true));
        g.finish(x + 50, 50, "NEWS", true, None)
    }
    assert!(!g.reserve(28000, "NEWS", true));
    for n in 0..3 {
        let x = 28100 + n * 100;
        assert!(g.reserve(x, "NEWS", false));
        g.finish(x + 10, 10, "NEWS", false, None)
    }
    assert!(!g.reserve(30050, "NEWS", false));
    assert!(g.reserve(30051, "NEWS", false));
}
#[test]
fn congestion_and_quote_priority() {
    let mut gate = Gate::default();
    assert!(gate.reserve(1000, "QUOTE", false));
    assert!(!gate.reserve(1001, "NOTICE", true));
    gate.finish(6000, 5000, "QUOTE", false, None);
    assert_eq!(gate.slow, 3);
    assert!(!gate.reserve(12000, "NEWS", true));
    assert!(gate.reserve(18000, "NEWS", true));
    gate.finish(19000, 1000, "NEWS", true, Some("rate_limit"));
    assert!(!gate.reserve(83000, "NEWS", true));
    assert!(gate.reserve(83000, "QUOTE", false));
    gate.finish(84000, 1000, "QUOTE", false, None);
    assert!(gate.reserve(84001, "NEWS", true));
    gate.finish(84002, 1, "NEWS", true, Some("rate_limit"));
    assert!(gate.resume >= 214002);
}
#[test]
fn session_boundaries() {
    assert_eq!(Session::at(t("28T09:00:00")), Session::Before);
    assert_eq!(Session::at(t("28T09:30:00")), Session::Day);
    assert_eq!(Session::at(t("28T12:30:00")), Session::After);
    assert_eq!(Session::at(t("28T13:00:00")), Session::Day);
    assert_eq!(Session::at(t("28T15:30:00")), Session::After);
    assert_eq!(Session::at(t("27T10:30:00")), Session::Rest);
}
#[test]
fn unambiguous_review_dates() {
    let input = json!({"as_of":"2026-12-28T21:30:00+08:00","desk":{"plans":[
        {"symbol":"A","updated_at":"2026-12-24T22:00:00Z","status":"active"},
        {"symbol":"B","status":"draft"}]},"events":[
            {"id":1,"symbol":"A","important":true,"day":"2026-12-24"},
            {"id":2,"symbol":"A","important":true,"day":"2026-12-25"},
            {"id":3,"symbol":"A","important":true,"day":"2026-12-26","topic":"风险"},
            {"id":4,"symbol":"A","important":true,"day":"2026-12-31","kind":"EARNINGS"},
            {"id":5,"symbol":"A","important":true,"day":"2027-01-01","kind":"EARNINGS"}]});
    let c = monitor::checks(&input);
    assert_eq!(c.as_array().unwrap().len(), 1);
    assert_eq!(c[0]["events"], json!([3]));
    assert_eq!(c[0]["risk"], json!([3]));
    assert_eq!(c[0]["same_day"], json!([2]));
    assert_eq!(c[0]["upcoming"], json!([4]));
}
#[test]
fn plan_hit_preempts_but_is_not_repeated() {
    let time = t("28T10:00:00");
    let data = json!({"groups":[{"symbols":["A","B"]}],"names":{"A":"甲","B":"乙"},
      "desk":{"plans":[{"symbol":"B","period":"5m","status":"active"},{"symbol":"B","status":"draft"}]}});
    let p = pool(&data);
    assert_eq!(p.len(), 2);
    assert_eq!(p["B"], 1);
    let hits = json!([{"symbol":"B","period":"5m","detected_at":time/1000-10}]);
    let mut last = BTreeMap::new();
    last.insert("B/NEWS".into(), time - 120000);
    last.insert("B/NOTICE".into(), time - 120000);
    for kind in ["NEWS", "NOTICE"] {
        let j = next(&data, &p, time, &last, &hits).unwrap();
        assert_eq!(j.tier, 0);
        assert_eq!(j.req["type"], kind);
        last.insert(j.key, time);
    }
    assert_ne!(next(&data, &p, time, &last, &hits).unwrap().tier, 0);
}
#[test]
fn market_day_simulation() {
    let mut fixture = json!({"names":{},"groups":[{"symbols":[]}],"desk":{"plans":[]}});
    for i in 0..115 {
        let code = format!("SH.{:06}", i);
        fixture["names"][&code] = json!(code);
        fixture["groups"][0]["symbols"]
            .as_array_mut()
            .unwrap()
            .push(json!(code));
        if i < 26 {
            fixture["desk"]["plans"]
                .as_array_mut()
                .unwrap()
                .push(json!({"symbol":code,"status":if i<14{"active"}else{"draft"}}));
        }
    }
    let data = &fixture;
    let targets = pool(data);
    let mut last = BTreeMap::new();
    let mut gate = Gate::default();
    let mut peak = 0;
    let mut first_pass = HashSet::new();
    let mut count = [0; 5];
    let start = t("28T09:30:00");
    let end = t("28T15:00:00");
    let mut cursor = start;
    let mut active_max_delay = 0;
    let mut cold_sweep = 0;
    let mut previous_session = None;
    let mut since = start;
    while cursor < end {
        let session = Session::at(cursor);
        if previous_session != Some(session) {
            previous_session = Some(session);
            since = cursor;
        }
        if cursor >= gate.spacing {
            if let Some(job) = next(data, &targets, cursor, &last, &Value::Null) {
                if gate.reserve(cursor, "NEWS", true) {
                    let prev = last.insert(job.key.clone(), cursor + 850);
                    count[job.tier as usize] += 1;
                    if job.tier == 1 && session == Session::Day {
                        if let Some(prev) = prev {
                            active_max_delay =
                                active_max_delay.max(cursor - (prev + 300000).max(since))
                        }
                    }
                    if job.tier != 4 && first_pass.insert(job.key) {
                        cold_sweep = (cursor - start) / 1000;
                    }
                    peak = peak.max(gate.background.len());
                    gate.finish(cursor + 850, 850, "NEWS", true, None);
                    cursor += 850;
                }
            }
        }
        cursor += 350;
    }
    assert_eq!(first_pass.len(), targets.len() * 2);
    assert_eq!(count[4], 4);
    assert!(peak <= 7);
    assert!(active_max_delay < 60_000, "active delay {active_max_delay}");
    let output = json!({"simulation":true,"date":"2026-12-28","start":"09:30","end":"15:00","job_ms":850,"symbols":targets.len(),
       "peak_30s":peak,"actions_by_priority":count,"cold_sweep_seconds":cold_sweep,"max_active_delay_seconds":active_max_delay as f64/1000.});
    println!("{}", output);
}
