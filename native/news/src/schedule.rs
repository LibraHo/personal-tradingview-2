use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
pub fn local(ms: i64) -> DateTime<FixedOffset> {
    DateTime::from_timestamp_millis(ms)
        .unwrap()
        .with_timezone(&FixedOffset::east_opt(28800).unwrap())
}
pub fn stamp(ms: i64) -> String {
    local(ms).to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}
pub fn parse_time(v: &Value) -> i64 {
    v.as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

#[derive(Copy, Clone, PartialEq, Debug)]
pub enum Session {
    Day,
    Before,
    After,
    Rest,
}
impl Session {
    pub fn at(t: i64) -> Self {
        let dt = local(t);
        if dt.weekday().num_days_from_monday() >= 5 {
            return Self::Rest;
        }
        match dt.hour() * 60 + dt.minute() {
            480..=554 => Self::Before,
            555..=690 | 780..=899 => Self::Day,
            691..=779 | 900..=1379 => Self::After,
            _ => Self::Rest,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "盘中",
            Self::Before => "盘前",
            Self::After => "休市时段",
            Self::Rest => "夜间或周末",
        }
    }
    pub fn intervals(self) -> [i64; 3] {
        match self {
            Self::Day => [5, 30, 60],
            Self::Before => [10, 30, 60],
            Self::After => [30, 60, 120],
            Self::Rest => [120, 240, 360],
        }
    }
    pub fn sync_ms(self) -> i64 {
        match self {
            Self::Day => 90_000,
            Self::Before => 180_000,
            Self::After => 900_000,
            Self::Rest => 3600_000,
        }
    }
}
pub type Pool = BTreeMap<String, u8>;
pub fn pool(data: &Value) -> Pool {
    let mut pool = Pool::new();
    for group in data["groups"].as_array().unwrap() {
        for code in group["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
        {
            if data["names"][code].is_string() {
                pool.insert(code.to_owned(), 3);
            }
        }
    }
    for p in data["desk"]["plans"].as_array().unwrap() {
        let code = p["symbol"].as_str().unwrap_or_default();
        if !data["names"][code].is_string() {
            continue;
        }
        let priority = match p["status"].as_str() {
            Some("active") => 1,
            Some("draft") => 2,
            _ => continue,
        };
        let old = pool.entry(code.to_owned()).or_insert(priority);
        *old = priority.min(*old);
    }
    pool
}
#[derive(Clone, Debug)]
pub struct Job {
    pub req: Value,
    pub key: String,
    pub tier: u8,
    pub reason: String,
}
pub fn single(symbol: &str, kind: &str, data: &Value) -> Job {
    Job {
        req: json!({"type":kind,"symbol":symbol,"name":data["names"][symbol]}),
        key: format!("{symbol}/{kind}"),
        tier: 0,
        reason: "按需查询".into(),
    }
}
pub fn next(
    data: &Value,
    targets: &Pool,
    t: i64,
    last: &BTreeMap<String, i64>,
    hits: &Value,
) -> Option<Job> {
    let session = Session::at(t);
    let date = local(t).date_naive();
    let mut best = None;
    let mut score = (-1i64, 0i64);
    for (code, tier) in targets {
        let hit = if *tier == 1 {
            hits.as_array()
                .into_iter()
                .flatten()
                .filter(|h| {
                    h["symbol"] == *code
                        && data["desk"]["plans"].as_array().unwrap().iter().any(|p| {
                            p["status"] == "active"
                                && p["symbol"] == *code
                                && p["period"] == h["period"]
                        })
                })
                .filter_map(|h| h["detected_at"].as_f64())
                .map(|v| {
                    if v < 1e11 {
                        (v * 1000.) as i64
                    } else {
                        v as i64
                    }
                })
                .filter(|&ms| ms <= t && ms > t - 300000)
                .max()
        } else {
            None
        };
        for kind in ["NEWS", "NOTICE"] {
            let key = format!("{code}/{kind}");
            let at = *last.get(&key).unwrap_or(&0);
            let urgent = hit.is_some_and(|event| event > at && t - at >= 60_000);
            let wait = session.intervals()[*tier as usize - 1] * 60_000;
            if !urgent && at != 0 && t - at < wait {
                continue;
            }
            // Reserve first pass for active plans, then age overdue jobs to prevent starvation.
            let rank = if urgent {
                1000
            } else if at == 0 {
                50 - i64::from(*tier) * 10
            } else {
                50 - i64::from(*tier) * 10 + ((t - at - wait) / 60_000).clamp(0, 15)
            };
            let candidate = (rank, -at);
            if candidate > score {
                score = candidate;
                let mut job = single(code, kind, data);
                job.tier = if urgent { 0 } else { *tier };
                job.reason = if urgent {
                    "同标的同周期监控已触发"
                } else {
                    ["", "执行中", "草稿", "自选"][*tier as usize]
                }
                .to_owned();
                best = Some(job);
            }
        }
    }
    // Four 7-day windows, advanced once a day. Each uses a normal background slot.
    if score.0 < 35 && !targets.is_empty() {
        for slot in 0..4 {
            let key = format!("calendar/{slot}");
            if last
                .get(&key)
                .is_some_and(|ms| local(*ms).date_naive() >= date)
            {
                continue;
            }
            let start = date + chrono::Days::new(7 * slot);
            return Some(Job {
                req: json!({"type":"CALENDAR","start":start.to_string(),"symbols":targets.keys().collect::<Vec<_>>()}),
                key,
                tier: 4,
                reason: "每日财报日历".into(),
            });
        }
    }
    best
}

#[derive(Default)]
pub struct Gate {
    pub background: VecDeque<i64>,
    pub all: VecDeque<i64>,
    pub resume: i64,
    pub spacing: i64,
    pub in_flight: bool,
    pub quote_busy: bool,
    pub quote_next: i64,
    pub failures: u32,
    pub rejected: u64,
    pub slow: u32,
    pub reason: &'static str,
}
impl Gate {
    pub fn cleanup(&mut self, t: i64) {
        self.background.retain(|ms| *ms >= t - 30_000);
        self.all.retain(|ms| *ms >= t - 30_000);
    }
    pub fn reserve(&mut self, t: i64, kind: &str, bg: bool) -> bool {
        self.cleanup(t);
        if kind == "QUOTE" {
            if self.quote_busy || t < self.quote_next {
                self.rejected += 1;
                return false;
            }
            self.quote_busy = true;
            self.quote_next = t + 3500;
            return true;
        }
        if self.in_flight
            || t < self.resume
            || self.all.len() >= 10
            || (bg && (self.quote_busy || self.background.len() >= 7 || t < self.spacing))
        {
            if !bg {
                self.rejected += 1
            }
            return false;
        }
        self.in_flight = true;
        if kind != "META" {
            self.all.push_back(t);
            if bg {
                self.background.push_back(t);
                self.spacing = t + if self.slow > 0 { 9300 } else { 4600 };
            }
        }
        true
    }
    pub fn finish(
        &mut self,
        t: i64,
        elapsed: i64,
        kind: &str,
        bg: bool,
        error: Option<&'static str>,
    ) {
        if kind == "QUOTE" {
            self.quote_busy = false
        } else {
            self.in_flight = false;
            // Charge the last request through its completion, including connection setup.
            if kind != "META" {
                if let Some(v) = self.all.back_mut() {
                    *v = t
                }
                if bg {
                    if let Some(v) = self.background.back_mut() {
                        *v = t
                    }
                }
            }
        }
        if let Some(error) = error {
            self.failures = (self.failures + 1).min(5);
            let wait = if error == "rate_limit" {
                65_000
            } else {
                15_000
            } * (1i64 << (self.failures - 1));
            self.resume = self.resume.max(t + wait.min(600_000));
            self.reason = error;
            self.slow = 3;
        } else if kind != "META" {
            if kind != "QUOTE" {
                self.failures = 0;
            }
            if elapsed > 3500 {
                self.slow = 3;
                self.spacing = self.spacing.max(t + 9300);
                self.reason = "slow";
            } else if bg {
                self.slow = self.slow.saturating_sub(1);
            }
        }
    }
}
