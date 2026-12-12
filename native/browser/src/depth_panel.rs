//! Per-symbol preference synchronization and chart price-line selection.
use std::{cell::RefCell, cmp::Ordering};

const READY: u8 = 1;
const LOADING: u8 = 2;
const SAVING: u8 = 4;
const DIRTY: u8 = 8;

// Return the next flags and the action for the browser's storage/HTTP adapter.
// Callers retain the flags alongside the symbol's original extensible JSON object.
#[no_mangle]
pub extern "C" fn depth_settings_event(mut flags: u8, event: u8) -> u32 {
    let mut action = 0;
    match event {
        0 if flags & (READY | LOADING) == 0 => {
            flags |= LOADING;
            action = 1; // read remote settings
        }
        1 | 2 => {
            flags = (flags | READY) & !LOADING;
            action = if event == 1 { 2 } else { 3 }; // publish remote or local
        }
        3 if flags & READY != 0 => {
            flags |= DIRTY;
            action = 4; // publish a patch and schedule persistence
        }
        4 if flags & (SAVING | DIRTY) == DIRTY => {
            flags = (flags | SAVING) & !DIRTY;
            action = 5; // begin PUT
        }
        5 | 6 => {
            flags &= !SAVING;
            action = if flags & DIRTY != 0 {
                6
            } else if event == 5 {
                7
            } else {
                8
            };
        }
        _ => {}
    }
    ((flags as u32) << 8) | action
}

#[no_mangle]
pub extern "C" fn depth_settings_idle(flags: u8) -> bool {
    flags & (LOADING | SAVING | DIRTY) == 0
}

#[derive(Default)]
struct Selection {
    rows: Vec<(u32, u8, f64)>,
    limit: usize,
    amount: f64,
    qty: f64,
    indices: Vec<u32>,
}
thread_local! { static CHART: RefCell<Selection> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn depth_lines_begin(
    enabled: bool,
    hidden: bool,
    active: bool,
    cached: bool,
    amount: f64,
    qty: f64,
    count: f64,
) -> bool {
    CHART.with_borrow_mut(|s| {
        s.rows.clear();
        s.indices.clear();
        s.limit = count.clamp(1., 8.) as usize;
        s.amount = amount;
        s.qty = qty;
    });
    enabled && !hidden && (active || cached)
}

#[no_mangle]
pub extern "C" fn depth_lines_level(index: u32, side: u8, amount: f64, qty: f64) {
    CHART.with_borrow_mut(|s| {
        if side < 2 && amount >= s.amount && qty >= s.qty {
            s.rows.push((index, side, amount));
        }
    })
}

#[no_mangle]
pub extern "C" fn depth_lines_finish() -> usize {
    CHART.with_borrow_mut(|s| {
        s.rows.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(Ordering::Equal))
        });
        let mut counts = [0; 2];
        for &(i, side, _) in &s.rows {
            let used = &mut counts[side as usize];
            if *used < s.limit {
                s.indices.push(i);
                *used += 1;
            }
        }
        s.indices.len()
    })
}

#[no_mangle]
pub extern "C" fn depth_lines_index(i: usize) -> u32 {
    CHART.with_borrow(|s| s.indices[i])
}

#[cfg(target_arch = "wasm32")]
mod view {
    use crate::{analytics_view::number, limit_board::escape};
    use serde::Deserialize;
    use serde_json::{json, Value};
    use std::{cell::RefCell, fmt::Write};

    #[derive(Deserialize)]
    struct Level {
        side: String,
        price: f64,
        qty: f64,
        amount: f64,
        cached: bool,
    }
    #[derive(Deserialize)]
    struct Quote {
        active: bool,
        bids: String,
        asks: String,
        time: String,
        source: String,
    }
    #[derive(Deserialize)]
    struct Panel {
        enabled: bool,
        hidden: bool,
        error: String,
        quote: Option<Quote>,
        lines: Vec<Level>,
    }

    thread_local! {
        static INPUT: RefCell<Vec<u8>> = RefCell::default();
        static HTML: RefCell<String> = RefCell::default();
    }
    #[no_mangle]
    pub extern "C" fn depth_panel_input(size: usize) -> *mut u8 {
        INPUT.with_borrow_mut(|buf| {
            buf.resize(size, 0);
            buf.as_mut_ptr()
        })
    }
    /// One owner per mounted chart or trading ticket. A cancellation invalidates
    /// the read even when aborting the underlying fetch races with JSON decoding.
    #[derive(Default)]
    struct Poll {
        generation: u32,
        pending: bool,
        trade: bool,
        symbol: String,
    }
    thread_local! {static POLL:RefCell<Poll>=RefCell::default();}

    fn stock(symbol: &str) -> bool {
        let Some(code) = symbol.strip_prefix("US.") else {
            return false;
        };
        (1..=12).contains(&code.len())
            && code.as_bytes()[0].is_ascii_uppercase()
            && code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.')
    }

    impl Poll {
        fn event(&mut self, e: &Value) -> Value {
            match e["action"].as_str() {
                Some("cancel") => {
                    self.pending = false;
                    Value::Null
                }
                Some("begin") => {
                    self.pending = false;
                    if e["enabled"] != true || e["hidden"] == true {
                        return Value::Null;
                    }
                    let symbol = e["symbol"].as_str().unwrap_or_default();
                    self.trade = e["trade"] == true;
                    if self.trade && !stock(symbol) {
                        return json!({"error":"请输入完整的 US.股票代码"});
                    }
                    self.generation = self.generation.wrapping_add(1).max(1);
                    self.pending = true;
                    self.symbol = symbol.to_owned();
                    let endpoint = if self.trade {
                        "/api/market/depth"
                    } else {
                        "/api/depth"
                    };
                    json!({"id":self.generation,"url":format!("{endpoint}?symbol={}",e["encoded"].as_str().unwrap_or_default()),
                        "timeout":if self.trade {5000} else {12000},"noStore":self.trade})
                }
                Some("finish") if self.pending && e["id"] == self.generation => {
                    self.pending = false;
                    let error = if self.trade && e["aborted"] == true {
                        "盘口读取超时"
                    } else if e["ok"] != true {
                        e["message"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("盘口读取失败")
                    } else if e["levels"] != true
                        || ((self.trade || !e["symbol"].is_null()) && e["symbol"] != self.symbol)
                    {
                        "盘口数据不完整"
                    } else {
                        ""
                    };
                    json!({"error":error,"delay":2000})
                }
                _ => Value::Null,
            }
        }
    }

    #[no_mangle]
    pub extern "C" fn depth_poll_event() -> *const u8 {
        let event: Value = INPUT.with_borrow(|buf| serde_json::from_slice(buf).unwrap_or_default());
        let result = POLL.with_borrow_mut(|p| p.event(&event));
        HTML.with_borrow_mut(|out| {
            *out = result.to_string();
            out.as_ptr()
        })
    }

    fn render(panel: &Panel) -> String {
        let note = if !panel.enabled {
            "已关闭，可先调整阈值。".to_owned()
        } else if !panel.error.is_empty() {
            format!("读取失败，已清除旧线：{}", escape(&panel.error))
        } else if panel.hidden {
            "页面隐藏，已暂停读取".to_owned()
        } else if let Some(q) = &panel.quote {
            format!(
                "{} · 买 {} / 卖 {} 档 · 读取 {}",
                if q.active {
                    "当前时段盘口"
                } else {
                    "休市 / 时段未确认，属于缓存"
                },
                escape(&q.bids),
                escape(&q.asks),
                escape(&q.time)
            )
        } else {
            "正在读取盘口…".to_owned()
        };
        let mut html = format!(r#"<p class="depth-note">{note}</p>"#);
        if let Some(q) = &panel.quote {
            let source = if q.source.is_empty() {
                "未提供；读取时间不等于行情更新时间".into()
            } else {
                format!("：{}", escape(&q.source))
            };
            write!(html, r#"<small class="depth-note">行情源时间{source}。合计挂单可撤销，不代表单笔机构单或确定的支撑阻力。</small>"#).unwrap();
        }
        html.push_str(r#"<div class="depth-levels">"#);
        for line in &panel.lines {
            let (class, side) = if line.side == "buy" {
                ("depth-buy", "买")
            } else {
                ("depth-sell", "卖")
            };
            write!(
                html,
                r#"<span class="{class}">{}{side} {} · {} 股 · ${}</span>"#,
                if line.cached { "缓存 " } else { "" },
                number(line.price, if line.price >= 1. { 2 } else { 4 }),
                number(line.qty, -4),
                number(line.amount, -4)
            )
            .unwrap();
        }
        html.push_str("</div>");
        if panel.quote.as_ref().is_some_and(|q| q.active)
            && panel.lines.is_empty()
            && panel.error.is_empty()
        {
            html.push_str(r#"<small class="depth-note">没有达到筛选条件的价位，可以降低金额或股数门槛。</small>"#)
        }
        html
    }
    #[no_mangle]
    pub extern "C" fn depth_panel_render(shell: bool) -> *const u8 {
        HTML.with_borrow_mut(|out| {
            if shell {
                out.clear();
                out.push_str(include_str!("depth_controls.html").trim());
            } else {
                *out = INPUT.with_borrow(|buf| {
                    serde_json::from_slice(buf)
                        .map(|p: Panel| render(&p))
                        .unwrap_or_default()
                });
            }
            out.as_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn depth_panel_size() -> usize {
        HTML.with_borrow(String::len)
    }
}
