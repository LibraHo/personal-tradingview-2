//! State of an open analysis archive. Each mounted panel has a separate WASM instance.
use crate::limit_board::escape;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{cell::RefCell, fmt::Write};

#[derive(Deserialize)]
struct Row {
    id: String,
    symbol: String,
    period: String,
    mode: String,
    completed: String,
    period_label: String,
    display_time: String,
}
#[derive(Deserialize)]
struct Page {
    symbol: Option<String>,
    reports: Vec<Row>,
    next: Option<f64>,
}
#[derive(Default)]
struct Archive {
    background: Background,
    scoped: bool,
    rows: Vec<Row>,
    next: Option<f64>,
    cursor: Option<f64>,
    busy: bool,
    error: String,
    input: Vec<u8>,
    output: String,
}
thread_local! {static STATE:RefCell<Archive>=RefCell::default();}

#[no_mangle]
pub extern "C" fn archive_input(size: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.input.resize(size, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn archive_begin(older: bool) -> bool {
    STATE.with_borrow_mut(|s| {
        if older {
            if s.busy || s.next.is_none_or(|v| v == 0.) || s.cursor == s.next {
                return false;
            }
            s.cursor = s.next;
        }
        s.busy = true;
        s.error.clear();
        true
    })
}
#[no_mangle]
pub extern "C" fn archive_cursor() -> f64 {
    STATE.with_borrow(|s| s.cursor.unwrap_or(0.))
}
#[no_mangle]
pub extern "C" fn archive_page() -> i32 {
    STATE.with_borrow_mut(|s| {
        let Ok(page) = serde_json::from_slice::<Page>(&s.input) else {
            return -1;
        };
        if s.cursor.is_none_or(|n| n == 0.) {
            s.rows.clear();
        }
        let offset = s.rows.len();
        s.scoped = page.symbol.is_some();
        s.rows.extend(page.reports.into_iter().filter(|row| {
            page.symbol.as_ref().is_none_or(|symbol| symbol == &row.symbol)
        }));
        s.next = page.next;
        s.busy = false;
        offset as i32
    })
}
#[no_mangle]
pub extern "C" fn archive_error(end_page: bool) {
    STATE.with_borrow_mut(|s| {
        s.error = String::from_utf8_lossy(&s.input).into_owned();
        if end_page {
            s.busy = false;
        }
    })
}
#[derive(Serialize)]
struct Chart<'a> {
    symbol: &'a str,
    period: &'a str,
    mode: &'a str,
}
#[derive(Serialize)]
struct Selection<'a> {
    id: &'a str,
    chart: Chart<'a>,
}

#[no_mangle]
pub extern "C" fn archive_selection(index: usize) -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.error.clear();
        s.output = s
            .rows
            .get(index)
            .map(|r| {
                let chart = Chart {
                    symbol: &r.symbol,
                    period: &r.period,
                    mode: &r.mode,
                };
                serde_json::to_string(&Selection { id: &r.id, chart })
                    .expect("archive selection contains only strings")
            })
            .unwrap_or_default();
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn archive_rows(start: usize) -> *const u8 {
    STATE.with_borrow_mut(|s|{
        s.output.clear();
        for (i,row) in s.rows.iter().enumerate().skip(start) {
            let mode=match row.mode.as_str() {"regular"=>"常规时段","extended"=>"盘前、常规及盘后","all"=>"全时段",_=>""};
            let action = if row.id.starts_with("draw-") && !row.id.starts_with("draw-chan-") {
                "查看画线"
            } else {
                "查看报告"
            };
            let _=write!(s.output,r#"<li><button type="button" data-row="{i}"><strong>{} · {}</strong><span>{mode} · <time datetime="{}">{}</time></span><small>{action}</small><svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="lucide lucide-chevron-right" aria-hidden="true"><path d="m9 18 6-6-6-6"/></svg></button></li>"#,escape(&row.symbol),escape(&row.period_label),escape(&row.completed),escape(&row.display_time));
        }
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn archive_footer() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        s.output.clear();
        if s.busy {
            s.output.push_str("<p role=\"status\">正在读取归档…</p>");
        }
        if !s.busy && s.error.is_empty() && s.rows.is_empty() {
            let message = if s.scoped {
                "<p>当前股票暂无分析归档。</p>"
            } else {
                "<p>本浏览器还没有已完成的分析。</p>"
            };
            s.output.push_str(message);
        }
        if !s.error.is_empty() {
            let _ = write!(
                s.output,
                "<p role=\"alert\">{} <button data-retry>重试</button></p>",
                escape(&s.error)
            );
        }
        if !s.busy && s.next.is_some_and(|v| v != 0.) {
            s.output.push_str("<button data-older>更早的分析</button>");
        }
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn archive_output_len() -> usize {
    STATE.with_borrow(|s| s.output.len())
}

/// A poll can resume from an archived report after the worker's transient job disappears.
#[no_mangle]
pub extern "C" fn report_poll_action(archived: bool, failures: u32, status: i32) -> u32 {
    match status {
        -1 if !archived && failures >= 3 => 3, // rethrow the original transport error
        -1 => 1,
        502..=504 if archived || failures < 3 => 1,
        404 if archived => 2,
        _ => 0,
    }
}

// The hook owns a separate instance. Claim a submission synchronously, before
// React paints, and keep it claimed after POST until its own poll settles.
#[derive(Default)]
enum Background {
    #[default]
    Idle,
    Submitting,
    Waiting(String),
}

impl Background {
    fn transition(&mut self, event: &Value) -> Value {
        let id = event["id"].as_str();
        let mut clear = false;
        let effect = match (event["action"].as_str(), &*self) {
            (Some("restore" | "start"), Self::Idle) => {
                if let Some(id) = id.filter(|_| crate::scan_history::truth(&event["symbol"])) {
                    *self = Self::Waiting(id.to_owned());
                    "watch"
                } else if event["action"] == "start" {
                    *self = Self::Submitting;
                    "submit"
                } else {
                    "ignore"
                }
            }
            (Some("submitted"), Self::Submitting) => {
                if let Some(id) = id {
                    *self = Self::Waiting(id.to_owned());
                    "watch"
                } else {
                    *self = Self::Idle;
                    "invalid"
                }
            }
            (Some("rejected"), Self::Submitting) => {
                *self = Self::Idle;
                "failed"
            }
            (Some(action @ ("done" | "failed")), Self::Waiting(active))
                if event["aborted"] != true && id == Some(active.as_str()) =>
            {
                // A newer visit can already own the sessionStorage entry.
                clear = event["savedId"].as_str() == id;
                *self = Self::Idle;
                action
            }
            _ => "ignore",
        };
        json!({"effect":effect,"busy":!matches!(self, Self::Idle),"clear":clear})
    }
}

#[no_mangle]
pub extern "C" fn report_background() -> *const u8 {
    STATE.with_borrow_mut(|s| {
        let event = serde_json::from_slice(&s.input).unwrap_or(Value::Null);
        s.output = s.background.transition(&event).to_string();
        s.output.as_ptr()
    })
}
