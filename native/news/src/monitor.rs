use crate::{bridge::Bridge, feed::Snapshot, schedule::*};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
fn cache_path() -> std::path::PathBuf {
    crate::data_file("runtime-cache.json")
}

pub fn checks(data: &Value) -> Value {
    let as_of = &data["as_of"].as_str().unwrap()[..10];
    let mut result = vec![];
    for plan in data["desk"]["plans"].as_array().unwrap() {
        if plan["status"] != "active" {
            continue;
        }
        let updated = parse_time(&plan["updated_at"]);
        if updated == 0 {
            continue;
        }
        let baseline = local(updated).date_naive();
        let mut ids = vec![];
        let mut risks = vec![];
        let mut same_day = vec![];
        let mut upcoming = vec![];
        for e in data["events"].as_array().unwrap() {
            if e["symbol"] != plan["symbol"] || e["important"] != true {
                continue;
            }
            let day = e["day"].as_str().unwrap_or_default();
            if day > as_of {
                if e["kind"] == "EARNINGS" {
                    let start = chrono::NaiveDate::parse_from_str(as_of, "%Y-%m-%d").unwrap();
                    if day <= (start + chrono::Days::new(3)).to_string().as_str() {
                        upcoming.push(e["id"].clone())
                    }
                }
            } else if day == baseline.to_string() {
                same_day.push(e["id"].clone())
            } else if day > baseline.to_string().as_str() {
                ids.push(e["id"].clone());
                if e["topic"] == "风险" {
                    risks.push(e["id"].clone())
                }
            }
        }
        let state = if !risks.is_empty() {
            "risk"
        } else if !ids.is_empty() || !upcoming.is_empty() {
            "review"
        } else if !same_day.is_empty() {
            "uncertain"
        } else {
            "none"
        };
        result.push(json!({"symbol":plan["symbol"],"period":plan["period"],"side":plan["side"],"updated_at":plan["updated_at"],"state":state,
             "events":ids,"risk":risks,"same_day":same_day,"upcoming":upcoming}));
    }
    Value::Array(result)
}

pub struct Monitor {
    pub ai: crate::analysis::Reviews,
    pub snapshot: RwLock<Arc<Snapshot>>,
    records: Mutex<Value>,
    metrics: Mutex<Metrics>,
    news: Mutex<Bridge>,
    quotes: Mutex<Bridge>,
}
#[derive(Default)]
struct Metrics {
    gate: Gate,
    last: BTreeMap<String, i64>,
    hits: Value,
    started: i64,
    mode: &'static str,
    cap: Option<u64>,
    trial_end: Option<i64>,
    meta: i64,
    actions: u64,
    failures: u64,
    cached: u64,
    latest: i64,
    events: VecDeque<Value>,
    high: usize,
    bg_high: usize,
    limited: u64,
    direct: u64,
    quotes: u64,
    sensor: bool,
}
fn restore() -> io::Result<Value> {
    if !cache_path().exists() {
        return Ok(json!({"records":{},"revision":0}));
    }
    let cache: Value = serde_json::from_slice(&fs::read(cache_path())?)?;
    if !cache["records"].is_object() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "cache invalid"));
    }
    Ok(cache)
}
fn save(v: &Value) -> io::Result<()> {
    let tmp = crate::data_file("runtime-cache.json.next");
    fs::write(&tmp, serde_json::to_vec(v)?)?;
    fs::rename(&tmp, cache_path())
}
impl Monitor {
    pub fn new(mode: &'static str, cap: Option<u64>) -> io::Result<Arc<Self>> {
        let records = restore()?;
        let data = Snapshot::merge(&records)?;
        let mut metrics = Metrics {
            started: now(),
            mode,
            cap,
            trial_end: cap.map(|_| now() + 180_000),
            ..Default::default()
        };
        for (key, v) in records["records"].as_object().unwrap() {
            if key != "META" {
                metrics.last.insert(key.clone(), parse_time(&v["at"]));
            }
        }
        metrics.latest = metrics.last.values().max().copied().unwrap_or(0);
        // Avoid a second burst on a fast restart.
        if crate::data_file("last-request.txt").exists() {
            let at = fs::read_to_string(crate::data_file("last-request.txt"))?
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            metrics.gate.resume = (at + 31_000).min(now() + 31_000);
        }
        Ok(Arc::new(Self {
            ai: Default::default(),
            snapshot: RwLock::new(Arc::new(data)),
            records: Mutex::new(records),
            metrics: Mutex::new(metrics),
            news: Mutex::new(Bridge::default()),
            quotes: Mutex::new(Bridge::default()),
        }))
    }
    pub fn view(&self) -> Arc<Snapshot> {
        self.snapshot.read().unwrap().clone()
    }
    pub fn count_read(&self) {
        self.metrics.lock().unwrap().cached += 1
    }
    pub fn store_reviews(&self, rows: &[Value]) -> Result<(), &'static str> {
        let mut guard = self.records.lock().unwrap();
        let snapshot = self.view();
        if !rows
            .iter()
            .all(|r| crate::analysis::current(&snapshot.data, r))
        {
            return Err("stale_plan");
        }
        let mut next = guard.clone();
        if next["analyses"].is_null() {
            next["analyses"] = json!([])
        }
        let stored = next["analyses"].as_array_mut().ok_or("cache_io")?;
        stored.retain(|v| {
            !rows
                .iter()
                .any(|r| r["event"] == v["event"] && r["plan"] == v["plan"])
        });
        stored.extend_from_slice(rows);
        if stored.len() > 400 {
            stored.drain(..stored.len() - 400);
        }
        next["revision"] = json!(now());
        let replacement = Snapshot::merge(&next).map_err(|_| "cache_io")?;
        save(&next).map_err(|_| "cache_io")?;
        *guard = next;
        *self.snapshot.write().unwrap() = Arc::new(replacement);
        Ok(())
    }
    fn commit(&self, job: &Job, packet: &Value) -> io::Result<()> {
        let mut guard = self.records.lock().unwrap();
        let mut next = guard.clone();
        let mut update = packet.clone();
        if packet["kind"] == "calendar" {
            update["refresh"] = json!(true)
        }
        if packet["kind"] == "news" {
            // Keep previously seen headlines if the upstream page has rotated.
            let mut known = std::collections::HashSet::new();
            let values = update["rows"].as_array_mut().unwrap();
            let key = |v: &Value| format!("{}|{}|{}", v["publish_time"], v["title"], v["url"]);
            for r in values.iter() {
                known.insert(key(r));
            }
            for r in guard["records"][&job.key]["rows"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if values.len() >= 240 {
                    break;
                }
                if known.insert(key(r)) {
                    values.push(r.clone())
                }
            }
        }
        next["records"][&job.key] = update;
        next["revision"] = json!(now());
        let replacement = Snapshot::merge(&next)?;
        save(&next)?;
        *guard = next;
        *self.snapshot.write().unwrap() = Arc::new(replacement);
        Ok(())
    }
    pub fn report(&self) -> Value {
        let view = self.view();
        let targets = pool(&view.data);
        let t = now();
        let mut m = self.metrics.lock().unwrap();
        m.gate.cleanup(t);
        let session = Session::at(t);
        let bands = (1..=3)
            .map(|tier| {
                let codes = targets
                    .iter()
                    .filter(|(_, v)| **v == tier)
                    .map(|(k, _)| k)
                    .collect::<Vec<_>>();
                let age = session.intervals()[tier as usize - 1];
                let due = codes
                    .iter()
                    .filter(|s| {
                        ["NEWS", "NOTICE"].iter().any(|k| {
                            t - m.last.get(&format!("{s}/{k}")).unwrap_or(&0) >= age * 60000
                        })
                    })
                    .count();
                json!({"tier":tier,"symbols":codes.len(),"minutes":age,"due":due})
            })
            .collect::<Vec<_>>();
        let wait = (m.gate.resume - t).max(0);
        let count = m.actions + m.direct + m.quotes;
        let ratio = if count == 0 {
            0.
        } else {
            m.failures as f64 * 100. / count as f64
        };
        let latencies = m
            .events
            .iter()
            .filter(|r| r["ok"] == true && r["type"] != "META")
            .filter_map(|r| r["latency_ms"].as_u64())
            .collect::<Vec<_>>();
        let mean = if latencies.is_empty() {
            None
        } else {
            Some(latencies.iter().sum::<u64>() / latencies.len() as u64)
        };
        json!({"mode":m.mode,"server_time":stamp(t),"session":session.label(),"started":stamp(m.started),
            "latest":if m.latest>0{Some(stamp(m.latest))}else{None},"revision":view.data["revision"],"tiers":bands,
            "collector":m.actions,"limit":m.cap,"manual":m.direct,"quotes":m.quotes,"cache_reads":m.cached,
            "failures":m.failures,"error_pct":ratio,"local_rejections":m.gate.rejected,"upstream_limits":m.limited,
            "backoff_seconds":(wait+999)/1000,"reason":m.gate.reason,"slow":m.gate.slow>0,
            "window":{"seconds":30,"auto":m.gate.background.len(),"auto_max":7,"total":m.gate.all.len(),"total_max":10,"peak_auto":m.bg_high,"peak_total":m.high},
            "mean_ms":mean,"recent":m.events,"monitor_feed":m.sensor,
            "checks":view.data["checks"].as_array().unwrap().iter().filter(|c|c["state"]=="risk"||c["state"]=="review").count()})
    }
    pub fn run(&self, job: Job, bg: bool) -> Result<Value, &'static str> {
        let kind = job.req["type"].as_str().unwrap();
        let instant = Instant::now();
        {
            let mut m = self.metrics.lock().unwrap();
            if bg && !matches!(m.mode, "collect" | "trial") {
                return Err("paused");
            }
            if !m.gate.reserve(now(), kind, bg) {
                return Err("busy");
            }
            if kind == "QUOTE" {
                m.quotes += 1
            } else if kind != "META" {
                if bg {
                    m.actions += 1
                } else {
                    m.direct += 1
                }
                m.high = m.high.max(m.gate.all.len());
                m.bg_high = m.bg_high.max(m.gate.background.len());
            }
        }
        let connection = if kind == "QUOTE" {
            &self.quotes
        } else {
            &self.news
        };
        if !matches!(kind, "QUOTE" | "META") {
            let _ = fs::write(crate::data_file("last-request.txt"), now().to_string());
        }
        let mut result = connection.lock().unwrap().call(&job.req);
        let ms = instant.elapsed().as_millis() as i64;
        if !matches!(kind, "QUOTE" | "META") {
            let _ = fs::write(crate::data_file("last-request.txt"), now().to_string());
        }
        if let Ok(packet) = &result {
            if kind != "QUOTE" && self.commit(&job, packet).is_err() {
                result = Err("cache_io");
            }
        }
        let t = now();
        let mut m = self.metrics.lock().unwrap();
        let err = result.as_ref().err().copied();
        m.gate.finish(t, ms, kind, bg, err);
        if let Ok(packet) = &result {
            if kind == "META" {
                m.meta = t;
                m.sensor = packet["hits"].is_array();
                m.hits = packet["hits"].clone();
            } else if kind != "QUOTE" {
                m.last.insert(job.key.clone(), t);
                m.latest = t;
            }
        } else {
            if kind != "META" {
                m.failures += 1
            }
            if err == Some("rate_limit") {
                m.limited += 1
            }
        }
        m.events.push_front(
            json!({"at":stamp(t),"symbol":job.req["symbol"],"type":kind,"reason":job.reason,
            "tier":job.tier,"ok":result.is_ok(),"failure":err,"latency_ms":ms,"background":bg,
            "rows":result.as_ref().ok().and_then(|v|v["rows"].as_array()).map(Vec::len)}),
        );
        m.events.truncate(30);
        result
    }
    // A timed test cannot leave collection running if its browser disappears.
    pub fn market_trial(&self) -> bool {
        let mut m = self.metrics.lock().unwrap();
        let t = now();
        if Session::at(t) != Session::Day
            || !matches!(m.mode, "cache" | "completed")
            || m.gate.in_flight
            || m.gate.quote_busy
            || t < m.gate.resume
        {
            return false;
        }
        m.meta = 0;
        m.mode = "trial";
        m.cap = Some(m.actions + 9);
        m.trial_end = Some(t + 75_000);
        true
    }
    pub fn set_running(&self, active: bool) {
        let mut m = self.metrics.lock().unwrap();
        if active == matches!(m.mode, "trial" | "collect") {
            return;
        }
        m.cap = None;
        m.trial_end = None;
        m.mode = if active { "collect" } else { "cache" };
        if active {
            m.meta = 0;
        }
    }
    pub fn start(self: &Arc<Self>) {
        let app = self.clone();
        std::thread::spawn(move || loop {
            let t = now();
            let view = app.view();
            let task = {
                let mut m = app.metrics.lock().unwrap();
                if !matches!(m.mode, "trial" | "collect") {
                    drop(m);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                if m.cap.is_some_and(|n| m.actions >= n) || m.trial_end.is_some_and(|end| t >= end)
                {
                    m.mode = "completed";
                    drop(m);
                    app.news.lock().unwrap().close();
                    continue;
                }
                if m.gate.in_flight || m.gate.quote_busy || t < m.gate.resume || t < m.gate.spacing
                {
                    None
                } else if t - m.meta >= Session::at(t).sync_ms() {
                    Some(Job {
                        req: json!({"type":"META"}),
                        key: "META".into(),
                        tier: 0,
                        reason: "同步计划与监控".into(),
                    })
                } else {
                    let targets = pool(&view.data);
                    let age = Session::at(t).intervals()[0] * 60_000;
                    // Refresh the event page's quote snapshot in the same budget as news.
                    let mut codes = targets.keys().map(|v| v.as_str()).collect::<Vec<_>>();
                    if !codes.contains(&"SH.000001") {
                        codes.push("SH.000001");
                    }
                    let quote = codes.chunks(150).enumerate().find_map(|(i, chunk)| {
                        let key = format!("SNAPSHOT/{i}");
                        let due = t - m.last.get(&key).copied().unwrap_or(0) >= age;
                        due.then(|| Job {
                            key,
                            req: json!({"type":"SNAPSHOT","symbols":chunk}),
                            tier: 0,
                            reason: "更新事件行情快照".into(),
                        })
                    });
                    quote.or_else(|| next(&view.data, &targets, t, &m.last, &m.hits))
                }
            };
            if let Some(job) = task {
                let _ = app.run(job, true);
            }
            std::thread::sleep(Duration::from_millis(350));
        });
    }
}
