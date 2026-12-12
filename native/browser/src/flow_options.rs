//! The option-volume card shares no mutable state with the order-flow polling clock.
use crate::{analytics_view::number, limit_board::escape};
use serde_json::Value;
use std::{cell::RefCell, fmt::Write};

#[derive(Default)]
struct Options {
    input: Vec<u8>,
    html: String,
    dates: Vec<String>,
    expiry: String,
    profile: Option<(String, Vec<Value>)>,
    loaded: bool,
    date_error: String,
    error: String,
    ticket: u32,
    pending: Option<Read>,
}

#[derive(Clone, Copy, PartialEq)]
enum Read {
    Dates,
    Profile,
}

impl Options {
    fn begin(&mut self, kind: Read) -> u32 {
        self.ticket = self.ticket.wrapping_add(1).max(1);
        self.pending = Some(kind);
        self.ticket
    }
    fn accept(&mut self, ticket: u32, kind: Read) -> bool {
        if self.ticket != ticket || self.pending != Some(kind) {
            return false;
        }
        self.pending = None;
        true
    }
}
thread_local! { static CARD:RefCell<Options>=RefCell::default(); }

#[no_mangle]
pub extern "C" fn flow_options_input(n: usize) -> *mut u8 {
    CARD.with_borrow_mut(|s| {
        s.input.resize(n, 0);
        s.input.as_mut_ptr()
    })
}

// A failed initial lookup has no expiry. Refresh must retry the calendar,
// while a confirmed empty calendar remains distinct from a failed request.
#[no_mangle]
pub extern "C" fn flow_options_refresh() -> u8 {
    CARD.with_borrow(|s| {
        if !s.date_error.is_empty() {
            1
        } else if !s.expiry.is_empty() {
            2
        } else {
            0
        }
    })
}

#[no_mangle]
pub extern "C" fn flow_options_begin_dates() -> u32 {
    CARD.with_borrow_mut(|s| {
        s.loaded = false;
        s.dates.clear();
        s.expiry.clear();
        s.profile = None;
        s.error.clear();
        s.date_error.clear();
        s.begin(Read::Dates)
    })
}

fn failure(input: &[u8], timeout: bool) -> String {
    if timeout {
        return "期权行情读取超时，请刷新重试".into();
    }
    if input.is_empty() {
        return "期权行情读取失败".into();
    }
    String::from_utf8_lossy(input).into_owned()
}

#[no_mangle]
pub extern "C" fn flow_options_timeout() -> u32 {
    30000
}

#[no_mangle]
pub extern "C" fn flow_options_dates(ticket: u32, ok: bool, timeout: bool) -> bool {
    CARD.with_borrow_mut(|s| {
        if !s.accept(ticket, Read::Dates) {
            return false;
        }
        if ok && !timeout {
            let payload: Value = serde_json::from_slice(&s.input).unwrap_or_default();
            if let Some(dates) = payload["expirations"].as_array() {
                s.dates = dates
                    .iter()
                    .filter_map(|v| v.as_str().filter(|v| !v.is_empty()).map(str::to_owned))
                    .collect();
                if s.dates.len() == dates.len() {
                    s.expiry = s.dates.first().cloned().unwrap_or_default();
                    s.loaded = true;
                    return true;
                }
                s.dates.clear();
            }
            s.date_error = "期权到期日数据不完整".into();
        } else {
            s.date_error = failure(&s.input, timeout)
        }
        true
    })
}

#[no_mangle]
pub extern "C" fn flow_options_request(change: bool, refresh: bool) -> u32 {
    CARD.with_borrow_mut(|s| {
        if change {
            let next = String::from_utf8_lossy(&s.input).into_owned();
            if next == s.expiry || !s.dates.contains(&next) {
                return 0;
            }
            s.expiry = next;
        }
        if s.expiry.is_empty() {
            return 0;
        }
        s.error.clear();
        if refresh {
            s.profile = None
        }
        s.begin(Read::Profile)
    })
}

#[no_mangle]
pub extern "C" fn flow_options_reply(ticket: u32, ok: bool, timeout: bool) -> bool {
    CARD.with_borrow_mut(|s| {
        if !s.accept(ticket, Read::Profile) {
            return false;
        }
        if ok && !timeout {
            let mut payload: Value = serde_json::from_slice(&s.input).unwrap_or_default();
            if let Some(Value::Array(rows)) = payload.get_mut("rows").map(Value::take) {
                s.profile = Some((s.expiry.clone(), rows));
            } else {
                s.error = "期权成交量数据不完整".into();
            }
        } else {
            s.error = failure(&s.input, timeout)
        }
        true
    })
}

fn body(s: &Options) -> String {
    let mut out = String::new();
    let profile = s.profile.as_ref().filter(|(expiry, _)| expiry == &s.expiry);
    let rows = profile.map_or(&[][..], |(_, v)| v.as_slice());
    let error = if s.date_error.is_empty() {
        &s.error
    } else {
        &s.date_error
    };
    if !error.is_empty() {
        write!(out, "<p role='alert'>{}</p>", escape(error)).unwrap()
    } else if rows.is_empty() {
        let status = if s.loaded && s.dates.is_empty() {
            "该标的暂无可用到期日"
        } else if profile.is_none() {
            "等待行情…"
        } else {
            "该到期日暂无合约"
        };
        write!(out, "<p role='status'>{status}</p>").unwrap();
    }
    if rows.is_empty() {
        return out;
    }
    let maximum = rows.iter().fold(1_f64, |m, row| {
        m.max(row["call"].as_f64().unwrap_or(0.))
            .max(row["put"].as_f64().unwrap_or(0.))
    });
    out.push_str("<div class='market-flow-scroll'><table class='market-table flow-strikes'><thead><tr><th>Call</th><th>行权价</th><th>Put</th></tr></thead><tbody>");
    for row in rows {
        out.push_str("<tr>");
        for (field, class) in [("call", "flow-buy"), ("put", "flow-sell")] {
            if field == "put" {
                write!(
                    out,
                    "<th scope='row'>{}</th>",
                    number(row["strike"].as_f64().unwrap_or(0.), -3)
                )
                .unwrap();
            }
            let n = row[field].as_f64();
            write!(
                out,
                "<td class='{class}' style='--fill:{}%'>{}</td>",
                number(100. * n.unwrap_or(0.) / maximum, -1),
                n.map_or_else(|| "—".into(), |v| number(v, -2))
            )
            .unwrap();
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

#[no_mangle]
pub extern "C" fn flow_options_render(part: u8) -> *const u8 {
    CARD.with_borrow_mut(|s|{
        s.html=match part{
            0=>"<h3>期权成交量</h3><label>到期日 <select></select></label><button>刷新</button><p>当日合约成交量（张） · — 表示未取得数据</p>".into(),
            1 if s.dates.is_empty()=>"<option value=''>暂无到期日</option>".into(),
            1=>s.dates.iter().map(|d|format!("<option>{}</option>",escape(d))).collect(),
            2=>s.expiry.clone(),
            _=>body(s),
        };
        s.html.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn flow_options_size() -> usize {
    CARD.with_borrow(|s| s.html.len())
}
