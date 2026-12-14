//! One feed per chart tile. The host owns sockets, timers and the original bar objects.
use serde_json::{json, Value};
use std::cell::RefCell;

const NORMAL_RETRY: u32 = 5_000;
const DENIED_RETRY: u32 = 300_000;
const REVISION_NOTICE: &str = "行情来源或复权基准已更新，请返回实时图表重新加载";

#[derive(Clone, Copy)]
enum Navigation {
    Earlier { before: i64, jump: bool },
    Date { from: i64, to: i64 },
}

#[derive(Default)]
struct Feed {
    formulas: FormulaQueue,
    navigation: Option<Navigation>,
    sequence: u32,
    query: String,
    long: bool,
    raw: bool,
    secure: bool,
    revision: String,
    initialized: bool,
    historic: bool,
    opened: bool,
    live: bool,
    supported: bool,
    retry: u32,
    request: u32,
    loading: bool,
    // A provider may recover while the socket stays open, or while an older
    // HTTP snapshot is in flight. Coalesce the missing interval per tile.
    pending_recovery: bool,
    pending_revision: Option<String>,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub(crate) fn long_period(period: &str) -> bool {
    matches!(period, "1d" | "1w" | "1mo")
}

pub(super) fn daily_period(us: bool, period: &str) -> bool {
    long_period(period) || (!us && period == "240m")
}

fn plan(e: &Value) -> Value {
    let symbol = text(&e["symbol"]);
    let us = symbol.starts_with("US.");
    let period = text(&e["period"]);
    let long = long_period(period);
    let mode = if long { "regular" } else { text(&e["mode"]) };
    let daily = daily_period(us, period);
    let step = match period {
        "1mo" => 30 * 86400,
        "1w" => 7 * 86400,
        _ if daily => 86400,
        _ => period
            .strip_suffix('m')
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .saturating_mul(60),
    };
    let mut body = json!({"symbol":symbol,"period":period,"mode":mode});
    if e["raw"] == true {
        body["adjustment"] = json!("none");
    }
    json!({"mode":mode,"isUS":us,"daily":daily,"long":long,"step":step,
        "detailed":!us&&!daily,"sessions":us&&!long&&mode!="regular",
        "opening":!daily&&e["contract"]!=true,"indicator":body})
}

// Each tile has a separate queue. Only a dispatched batch consumes the
// refresh interval. Replacing a timer must not delay the first request.
#[derive(Default)]
struct FormulaQueue {
    ticket: u32,
    configuration: Value,
    last_start: Option<i64>,
    phase: FormulaPhase,
}

#[derive(Default, PartialEq)]
enum FormulaPhase {
    #[default]
    Idle,
    Scheduled,
    Running,
}

impl FormulaQueue {
    fn prepare(&mut self, e: &Value) -> Value {
        let configuration = json!([e["base"], e["indicators"]]);
        if self.configuration != configuration {
            self.configuration = configuration;
            self.last_start = None;
        }
        self.ticket = self.ticket.wrapping_add(1);
        self.phase = FormulaPhase::Scheduled;
        let mut batch = formula_requests(e, self.last_start);
        batch["ticket"] = self.ticket.into();
        batch
    }

    fn update(&mut self, e: &Value) -> bool {
        if e["ticket"] != self.ticket {
            return false;
        }
        match text(&e["action"]) {
            "startFormula" if self.phase == FormulaPhase::Scheduled => {
                self.phase = FormulaPhase::Running;
                self.last_start = e["now"].as_i64();
            }
            "finishFormula" if self.phase == FormulaPhase::Running => {
                self.phase = FormulaPhase::Idle;
            }
            "cancelFormula" => self.phase = FormulaPhase::Idle,
            _ => return false,
        }
        true
    }
}

fn formula_requests(e: &Value, previous: Option<i64>) -> Value {
    let now = e["now"].as_i64().unwrap_or_default();
    let delay = previous.map_or(350, |last| (10_000 - (now - last).max(0)).max(350));
    let mut jobs = Vec::new();
    for row in e["indicators"].as_array().into_iter().flatten() {
        if row["name"] != "PYTHON" {
            continue;
        }
        let id = &row["id"];
        let Ok(params) = serde_json::from_str::<Value>(text(&row["params"])) else {
            jobs.push(json!({"id":id,"error":"Python 指标参数 JSON 无效"}));
            continue;
        };
        let mut body = e["base"].clone();
        body["code"] = json!(text(&params["code"]));
        body["inputs"] = if params["inputs"].is_null() {
            json!({})
        } else {
            params["inputs"].clone()
        };
        jobs.push(json!({"id":id,"body":body}));
    }
    json!({"delay":delay,"jobs":jobs})
}

impl Feed {
    fn reset(&mut self, config: &Value) {
        let symbol = text(&config["symbol"]);
        let period = text(&config["period"]);
        let long = long_period(period);
        let mode = if long {
            "regular"
        } else {
            text(&config["mode"])
        };
        let raw = config["raw"] == true;
        *self = Self {
            formulas: FormulaQueue {
                ticket: self.formulas.ticket,
                ..Default::default()
            },
            sequence: self.sequence,
            request: self.request,
            query: format!("symbol={symbol}&period={period}&mode={mode}"),
            long,
            raw,
            secure: config["secure"] == true,
            supported: !raw,
            retry: NORMAL_RETRY,
            ..Self::default()
        };
    }

    fn snapshot(&mut self, event: &Value) -> Value {
        if event["id"] != self.request || !self.loading || self.historic {
            return Value::Null;
        }
        let meta = &event["meta"];
        if self.raw && meta["adjustment"] != "none" {
            return json!({"error":"数据源未返回不复权 K 线"});
        }
        let revision = text(&meta["series_revision"]);
        let changed = !self.revision.is_empty() && self.revision != revision;
        let first = !self.initialized || changed;
        self.revision = revision.to_owned();
        if self.pending_revision.as_deref() == Some(revision) {
            self.pending_revision = None;
        }
        if changed {
            self.navigation = None;
        }
        self.initialized = true;
        self.supported = !self.raw && meta["live_supported"] != false;
        if !self.supported {
            self.live = false;
        }
        let basis = text(&meta["adjustment_label"]);
        let notice = text(&meta["history_notice"]);
        let provider = text(&meta["provider"]);
        let mut labels = vec![provider, basis, notice];
        let live_label;
        let live_provider = text(&meta["live_provider"]);
        if !self.supported {
            labels.extend([text(&meta["live_reason"]), "定时刷新"]);
        } else if !live_provider.is_empty() && live_provider != provider {
            live_label = format!("实时 {live_provider}");
            labels.push(&live_label);
        }
        let description = labels
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let sync = meta["last_success"].as_f64().unwrap_or_default();
        let warning = text(&meta["error"]);
        let timeout = warning.contains("PacketErr.Timeout") || warning.contains("OpenD 历史 K 线请求超时");
        let warning = if timeout {"历史 K 线更新超时，当前数据可能滞后，请稍后刷新。"} else {warning};
        json!({"first":first,"changed":changed,"feed":{"description":description,"basis":basis,"notice":notice},
            "supported":self.supported,"stale":timeout || meta["stale"]==true,"warning":warning,
            "sync":(event["cache"]==true || sync!=0.).then_some(sync), "revalidate":meta["revalidate"]==true})
    }

    fn message(&mut self, msg: &Value) -> Value {
        if !self.supported {
            return Value::Null;
        }
        match text(&msg["type"]) {
            "status" if msg["live_supported"] == false => {
                self.live = false;
                self.supported = false;
                json!({"live":false,"disconnect":true})
            }
            "heartbeat" | "status" => {
                let connected = msg["connected"] == true;
                let recovered = connected && !self.live && self.opened && !self.historic;
                self.live = connected;
                if connected {
                    self.retry = NORMAL_RETRY;
                    self.opened = true;
                }
                if recovered && self.loading {
                    self.pending_recovery = true;
                }
                json!({"live":connected,"reload":recovered && !self.loading})
            }
            "bar" if !self.historic => {
                let revision = text(&msg["series_revision"]);
                if !revision.is_empty() && revision != self.revision {
                    if self.loading {
                        self.pending_revision = Some(revision.to_owned());
                    }
                    json!({"reload":!self.loading})
                } else {
                    json!({"append":true})
                }
            }
            "error" => {
                self.live = false;
                let denied = msg["code"] == "permission_denied";
                if denied {
                    self.retry = DENIED_RETRY;
                }
                if !denied && text(&msg["message"]).contains("PacketErr.Timeout") {
                    return json!({"live":false,"error":"OpenD 行情请求超时，正在等待连接恢复。","stale":true});
                }
                json!({"live":false,"error":msg["message"],"stale":denied})
            }
            _ => Value::Null,
        }
    }

    fn older_url(&self, before: i64) -> String {
        format!(
            "/api/bars/older?{}&before={before}{}",
            self.query,
            self.basis()
        )
    }
    fn window_url(&self, from: i64, to: i64, now: i64) -> String {
        let start = from - 7 * 86400;
        let end = (to + 86400).min(now);
        format!(
            "/api/bars/window?{}&start={start}&end={end}{}",
            self.query,
            self.basis()
        )
    }
    fn basis(&self) -> &'static str {
        if self.raw {
            "&adjustment=none"
        } else {
            ""
        }
    }
    fn navigate(&mut self, e: &Value) -> Option<Value> {
        if self.navigation.is_some() || e["ready"] != true {
            return None;
        }
        let (action, url) = if let Some(target) = e["target"].as_object() {
            let from = target.get("from")?.as_i64()?;
            let to = target.get("to")?.as_i64()?;
            (
                Navigation::Date { from, to },
                self.window_url(from, to, e["now"].as_i64()?),
            )
        } else {
            let before = e["before"].as_i64()?;
            if before <= 0 || e["more"] != true {
                return None;
            }
            (
                Navigation::Earlier {
                    before,
                    jump: e["jump"] == true,
                },
                self.older_url(before),
            )
        };
        self.sequence = self.sequence.wrapping_add(1);
        self.navigation = Some(action);
        Some(json!({"id":self.sequence,"url":url}))
    }

    fn validate(&mut self, revision: &Value, window: bool, empty: bool) -> Option<&'static str> {
        if text(revision) != self.revision {
            return Some(REVISION_NOTICE);
        }
        if window {
            if empty {
                return Some("该日期附近没有行情：可能为休市、未上市或数据源不提供");
            }
            self.historic = true;
        }
        None
    }

    // Only return the next viewport and cursor. Bar objects stay on the host.
    fn page(&mut self, e: &Value) -> Option<Value> {
        if e["id"] != self.sequence {
            return None;
        }
        let action = self.navigation?;
        let date = matches!(action, Navigation::Date { .. });
        let first = e["first"].as_i64();
        if let Some(message) = self.validate(&e["revision"], date, first.is_none()) {
            return Some(if date {
                json!({"notice":message})
            } else {
                json!({"error":message})
            });
        }
        Some(match action {
            Navigation::Date { from, to } => json!({
                "replace":true,"cursor":first,"more":true,"jump":{"from":from,"to":to},
                "notice":"已载入目标日期；点击实时可回到最新行情"
            }),
            Navigation::Earlier { before, jump } => {
                let next = e["next"].as_i64().unwrap_or(0);
                let progress =
                    chart_feed_page(before as f64, next as f64, e["more"] == true, f64::NAN);
                json!({"replace":false,"cursor":if progress==0{before}else{next},"more":progress>=2,
                    "jump":first.filter(|_|jump).map(|from|json!({"from":from,"to":before}))})
            }
        })
    }

    fn event(&mut self, e: &Value) -> Value {
        let q = &self.query;
        let basis = self.basis();
        match text(&e["action"]) {
            "plan" => plan(e),
            "formulas" => formula_requests(e, e["previous"].as_i64()),
            "prepareFormula" => self.formulas.prepare(e),
            "startFormula" | "finishFormula" | "cancelFormula" => json!(self.formulas.update(e)),
            "opening" => {
                let mut delay = 30_000;
                if e["status"] == "forming" {
                    if let (Some(at), Some(now)) = (e["confirmed"].as_f64(), e["now"].as_f64()) {
                        delay = (at * 1000. + 2200. - now).clamp(1000., 30_000.) as i64;
                    }
                }
                let issue = if e["stale"] == true {
                    format!("开盘高低线使用缓存：{}", text(&e["error"]))
                } else {
                    String::new()
                };
                json!({"delay":delay,"issue":issue})
            }
            "grid" => {
                let mut times = Vec::new();
                let Some(input) = e["times"].as_array() else {
                    return Value::Null;
                };
                for time in input {
                    let Some(t) = time.as_f64() else {
                        return Value::Null;
                    };
                    if t.fract() != 0.
                        || t > 9007199254740991.
                        || t <= times.last().copied().unwrap_or(0.)
                    {
                        return Value::Null;
                    }
                    times.push(t);
                }
                let last = e["last"].as_f64().unwrap_or_default();
                json!(&times[times.partition_point(|&t| t <= last)..])
            }
            "fill" => {
                let end = e["to"]
                    .as_i64()
                    .unwrap_or_default()
                    .min(e["now"].as_i64().unwrap_or_default());
                json!(format!("/api/bars/window?symbol={}&period={}&mode={}&adjustment=none&start={}&end={end}",
                    text(&e["symbol"]),text(&e["period"]),text(&e["mode"]),e["from"]))
            }
            "reset" => {
                self.reset(e);
                Value::Null
            }
            "begin" => {
                self.request = self.request.wrapping_add(1);
                self.loading = true;
                self.pending_recovery = false;
                self.pending_revision = None;
                let refresh = if e["force"] == true {
                    "&refresh=true"
                } else {
                    ""
                };
                let url = format!("/api/bars?{q}{basis}{refresh}");
                json!({"id":self.request,"cached":format!("{url}&prefer_cache=true"),"url":url})
            }
            "snapshot" => self.snapshot(e),
            "finish" => {
                let current = self.loading && e["id"] == self.request;
                let active = current && !self.historic;
                let reload = active
                    && self.supported
                    && (self.pending_recovery || self.pending_revision.is_some());
                if current {
                    self.loading = false;
                    self.pending_recovery = false;
                    self.pending_revision = None;
                }
                json!({"active":active,"reload":reload})
            }
            "window" => json!(self.window_url(
                e["from"].as_i64().unwrap_or_default(),
                e["to"].as_i64().unwrap_or_default(),
                e["now"].as_i64().unwrap_or_default()
            )),
            "older" => json!(self.older_url(e["before"].as_i64().unwrap_or_default())),
            "validate" => {
                json!(self.validate(&e["revision"], e["window"] == true, e["empty"] == true))
            }
            "navigate" => self.navigate(e).unwrap_or_default(),
            "page" => self.page(e).unwrap_or_default(),
            "endNavigation" => {
                let active = e["id"] == self.sequence && self.navigation.is_some();
                if active {
                    self.navigation = None;
                }
                json!(active)
            }
            "cancelNavigation" => {
                self.navigation = None;
                Value::Null
            }
            "return" => {
                self.navigation = None;
                self.initialized = false;
                self.historic = false;
                Value::Null
            }
            "stream" if self.supported && e["waiting"] != true => {
                let prefix = if self.secure { "market/" } else { "" };
                json!(format!("/api/{prefix}stream?{q}"))
            }
            "message" => self.message(&e["meta"]),
            "close" => {
                self.live = false;
                json!(self.supported.then_some(self.retry))
            }
            "poll" => json!(!self.historic && !self.loading && (self.long || !self.live)),
            _ => Value::Null,
        }
    }
}

thread_local! {
    static FEED:RefCell<Feed>=RefCell::default();
    static INPUT:RefCell<Vec<u8>>=RefCell::default();
    static OUTPUT:RefCell<Vec<u8>>=RefCell::default();
    static NUMBERS:RefCell<Vec<f64>>=RefCell::default();
    static ORDER:RefCell<Vec<u32>>=RefCell::default();
}
#[no_mangle]
pub extern "C" fn chart_feed_input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|buf| {
        buf.resize(len, 0);
        buf.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn chart_feed_output() -> *const u8 {
    OUTPUT.with_borrow(|buf| buf.as_ptr())
}
#[no_mangle]
pub extern "C" fn chart_feed_event() -> usize {
    let e: Value = INPUT.with_borrow(|buf| serde_json::from_slice(buf).unwrap_or_default());
    let result = FEED.with_borrow_mut(|f| f.event(&e));
    OUTPUT.with_borrow_mut(|buf| {
        buf.clear();
        serde_json::to_writer(&mut *buf, &result).unwrap();
        buf.len()
    })
}

#[no_mangle]
pub extern "C" fn chart_feed_numbers(len: usize) -> *mut f64 {
    NUMBERS.with_borrow_mut(|buf| {
        buf.resize(len, 0.);
        buf.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn chart_feed_indices() -> *const u32 {
    ORDER.with_borrow(|buf| buf.as_ptr())
}

#[link(wasm_import_module = "browser")]
extern "C" {
    // Browser Intl supplies the installed timezone rules for the exchange.
    fn exchange_wall_time(candidate_ms: f64, us: bool) -> f64;
}

#[no_mangle]
pub extern "C" fn chart_feed_date_window(utc_ms: f64, us: bool) -> *const f64 {
    // Solve the two midnights separately. Offsets can differ on a DST change.
    let midnight = |target: f64| {
        let mut candidate = target;
        for _ in 0..4 {
            let delta = unsafe { exchange_wall_time(candidate, us) } - target;
            if delta == 0. {
                break;
            }
            candidate -= delta;
        }
        candidate / 1000.
    };
    let bounds = [midnight(utc_ms), midnight(utc_ms + 86_400_000.) - 1.];
    NUMBERS.with_borrow_mut(|values| {
        values.clear();
        values.extend_from_slice(&bounds);
        values.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn chart_feed_extremes(from: f64, to: f64) -> usize {
    NUMBERS.with_borrow_mut(|values| {
        let (mut high, mut low, mut count) = (f64::NEG_INFINITY, f64::INFINITY, 0);
        for row in values.chunks_exact(3) {
            if row[0] >= from && row[0] <= to {
                // Math.max/min propagate invalid values and distinguish signed zeros.
                if row[1].is_nan() || (!high.is_nan() && row[1].total_cmp(&high).is_gt()) {
                    high = row[1];
                }
                if row[2].is_nan() || (!low.is_nan() && row[2].total_cmp(&low).is_lt()) {
                    low = row[2];
                }
                count += 1;
            }
        }
        if count != 0 {
            values[0] = high;
            values[1] = low;
        }
        count
    })
}

// Pass only timestamps or session codes across the WASM boundary. Retain the
// last input at each time, including corrections to the most recent live bar.
#[no_mangle]
pub extern "C" fn chart_feed_select(mode: u32) -> usize {
    NUMBERS.with_borrow(|values| {
        ORDER.with_borrow_mut(|order| {
            order.clear();
            let indices = 0..values.len() as u32;
            if mode == 0 {
                order.extend(indices);
                order.sort_by(|&a, &b| values[a as usize].total_cmp(&values[b as usize]));
                order.dedup_by(|next, previous| {
                    if values[*next as usize] == values[*previous as usize] {
                        *previous = *next;
                        true
                    } else {
                        false
                    }
                });
            } else {
                order.extend(indices.filter(|&i| match mode {
                    1 => values[i as usize] == 1.,
                    2 => values[i as usize] != 2.,
                    _ => true,
                }));
            }
            order.len()
        })
    })
}

// 0 = invalid/stalled cursor, 1 = exhausted, 2 = next gesture, 3 = continue toward target.
#[no_mangle]
pub extern "C" fn chart_feed_page(cursor: f64, next: f64, more: bool, target: f64) -> u32 {
    if !next.is_finite() || next <= 0. || next >= cursor {
        0
    } else if !more {
        1
    } else if next > target {
        3
    } else {
        2
    }
}

// Formula results can use a different time axis (e.g. more history or extended
// hours). An absent sample remains a gap and later corrections take precedence.
#[no_mangle]
pub extern "C" fn chart_feed_align(source: usize) -> *const u32 {
    NUMBERS.with_borrow(|times| {
        ORDER.with_borrow_mut(|out| {
            let (samples, bars) = times.split_at(source.min(times.len()));
            let lookup: std::collections::BTreeMap<_, _> = samples
                .iter()
                .enumerate()
                .map(|(i, t)| (t.to_bits(), i as u32))
                .collect();
            out.clear();
            out.extend(
                bars.iter()
                    .map(|t| lookup.get(&t.to_bits()).copied().unwrap_or(u32::MAX)),
            );
            out.as_ptr()
        })
    })
}

// The pane's dedicated feed instance holds sorted time/close pairs. Looking up
// a crosshair position must not serialize all chart bars on every pointer move.
thread_local! {static READOUT:RefCell<[f64;4]>=const{RefCell::new([0.;4])};}
#[no_mangle]
pub extern "C" fn chart_feed_readout(time: f64, outside: bool, ready: bool) -> *const f64 {
    NUMBERS.with_borrow(|data| {
        let len = data.len() / 2;
        let projected = outside || (len > 0 && time > data[(len - 1) * 2]);
        let mut hover = -1;
        if !projected && time.is_finite() {
            let (mut lo, mut hi) = (0, len);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if data[mid * 2] < time {
                    lo = mid + 1
                } else {
                    hi = mid
                }
            }
            if lo < len && data[lo * 2] == time {
                hover = lo as i32
            }
        }
        let index = if !ready || projected {
            -1
        } else if hover >= 0 {
            hover
        } else {
            len as i32 - 1
        };
        let mut change = f64::NAN;
        if index > 0 {
            let i = index as usize * 2 + 1;
            let prior = data[i - 2];
            if prior > 0. {
                change = (data[i] - prior) / prior * 100.;
            }
        }
        READOUT.with_borrow_mut(|out| {
            *out = [
                hover as f64,
                index as f64,
                change,
                u8::from(projected) as f64,
            ];
            out.as_ptr()
        })
    })
}
