//! One feed per chart tile. The host owns sockets, timers and the original bar objects.
use serde_json::{json, Value};
use std::cell::RefCell;

const NORMAL_RETRY: u32 = 5_000;
const DENIED_RETRY: u32 = 300_000;
const REVISION_NOTICE: &str = "行情来源或复权基准已更新，请返回实时图表重新加载";

#[derive(Default)]
struct Feed {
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
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

impl Feed {
    fn reset(&mut self, config: &Value) {
        let symbol = text(&config["symbol"]);
        let period = text(&config["period"]);
        let long = matches!(period, "1d" | "1w" | "1mo");
        let mode = if long {
            "regular"
        } else {
            text(&config["mode"])
        };
        let raw = config["raw"] == true;
        *self = Self {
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
        json!({"first":first,"changed":changed,"feed":{"description":description,"basis":basis,"notice":notice},
            "supported":self.supported,"stale":meta["stale"]==true,"warning":text(&meta["error"]),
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
            "status" if msg["connected"] == true => {
                self.live = true;
                self.retry = NORMAL_RETRY;
                let reload = self.opened && !self.historic;
                self.opened = true;
                json!({"live":true,"reload":reload})
            }
            "heartbeat" | "status" => {
                self.live = msg["connected"] == true;
                json!({"live":self.live})
            }
            "bar" if !self.historic => {
                let revision = text(&msg["series_revision"]);
                if !revision.is_empty() && revision != self.revision {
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
                json!({"live":false,"error":msg["message"],"stale":denied})
            }
            _ => Value::Null,
        }
    }

    fn event(&mut self, e: &Value) -> Value {
        let q = &self.query;
        let basis = if self.raw { "&adjustment=none" } else { "" };
        match text(&e["action"]) {
            "reset" => {
                self.reset(e);
                Value::Null
            }
            "begin" => {
                self.request = self.request.wrapping_add(1);
                self.loading = true;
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
                let current = e["id"] == self.request;
                if current {
                    self.loading = false;
                }
                json!(current && !self.historic)
            }
            "window" => {
                let start = e["from"].as_i64().unwrap_or_default() - 7 * 86400;
                let end = (e["to"].as_i64().unwrap_or_default() + 86400)
                    .min(e["now"].as_i64().unwrap_or_default());
                json!(format!(
                    "/api/bars/window?{q}&start={start}&end={end}{basis}"
                ))
            }
            "older" => json!(format!("/api/bars/older?{q}&before={}{basis}", e["before"])),
            "validate" => {
                if text(&e["revision"]) != self.revision {
                    return json!(REVISION_NOTICE);
                }
                if e["window"] == true {
                    if e["empty"] == true {
                        return json!("该日期附近没有行情：可能为休市、未上市或数据源不提供");
                    }
                    self.historic = true;
                }
                Value::Null
            }
            "return" => {
                self.initialized = false;
                self.historic = false;
                Value::Null
            }
            "stream" if self.supported => {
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
