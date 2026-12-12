//! Mounted order-flow panel. Keep prices and per-minute totals in the WASM instance.
use super::{Bar, Sequence, Snapshot};
use crate::{
    analytics_view::number,
    flow_view::{project_line, rank_levels},
    limit_board::escape,
};
use serde_json::Value;
use std::{cell::RefCell, fmt::Write};

#[derive(Default)]
struct Card {
    input: Vec<u8>,
    html: String,
    snapshot: Snapshot,
    last: Option<(u64, Sequence)>,
    cvd: f64,
    start: String,
    time: String,
    gap: bool,
    error: String,
    footprint: bool,
    selected: String,
    ticket: u32,
    pending: bool,
}
thread_local! {static CARD:RefCell<Card>=RefCell::default();}

fn minute_text(minute: u64) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        minute / 100000000,
        minute / 1000000 % 100,
        minute / 10000 % 100,
        minute / 100 % 100,
        minute % 100
    )
}

impl Card {
    fn update(&mut self, ticks: &[Value]) {
        let s = &mut self.snapshot;
        s.prior = self.last.clone();
        s.ticks.clear();
        s.minutes.clear();
        for (i, t) in ticks.iter().enumerate() {
            let (Some(seq), Some(time)) = (t["sequence"].as_str(), t["time"].as_str()) else {
                continue;
            };
            s.words.clear();
            s.words.extend(seq.encode_utf16());
            let len = s.words.len();
            s.words.extend(time.encode_utf16().take(19));
            let side = match t["direction"].as_str() {
                Some("BUY") => 1,
                Some("SELL") => 2,
                _ => 0,
            };
            if let Some(tick) = s.tick(
                len,
                t["price"].as_f64().unwrap_or_default(),
                t["volume"].as_f64().unwrap_or_default(),
                side,
                i as i32,
            ) {
                s.ticks.push(tick)
            }
        }
        let state = s.select();
        if state == 0 {
            return;
        }
        let first = &ticks[s.ticks[0].index as usize];
        let last = s.ticks.last().unwrap();
        self.time = ticks[last.index as usize]["time"]
            .as_str()
            .unwrap()
            .to_owned();
        self.last = Some((last.day(), last.seq.clone()));
        if state != 1 {
            self.start = first["time"].as_str().unwrap().to_owned();
            self.cvd = 0.;
            self.gap = state == 2;
        }
        self.cvd = s.finish(self.cvd, false);
    }

    fn body(&self) -> String {
        let mut out = String::new();
        if self.last.is_none() {
            if self.error.is_empty() {
                return "<p role='status'>等待常规时段逐笔成交…</p>".into();
            }
            return format!("<p role='alert'>{}</p>", escape(&self.error));
        }
        write!(
            out,
            "<p>美东常规时段 · 累计起点 {} · 最后一笔 {}</p>",
            escape(&self.start),
            escape(&self.time)
        )
        .unwrap();
        if self.gap {
            out.push_str("<p role='status'>近期逐笔出现数据缺口，已从可见成交重新累计。</p>")
        }
        if !self.error.is_empty() {
            write!(
                out,
                "<p role='alert'>更新暂停，保留上次结果。{}</p>",
                escape(&self.error)
            )
            .unwrap()
        }
        let bars = &self.snapshot.bars;
        if self.footprint {
            let mut selected = bars.last().unwrap();
            out.push_str("<label>1 分钟足迹 <select><option value=''>最新一分钟</option>");
            for b in bars.iter().rev() {
                let time = minute_text(b.minute);
                let attr = if time == self.selected {
                    selected = b;
                    " selected"
                } else {
                    ""
                };
                write!(out, "<option value='{time}'{attr}>{}</option>", &time[11..]).unwrap();
            }
            out.push_str("</select></label>");
            footprint(&mut out, selected);
        } else {
            let mut points = Vec::with_capacity(bars.len() * 2);
            for b in bars {
                points.extend([(b.minute / 100 % 100 * 60 + b.minute % 100) as f64, b.cvd]);
            }
            let zero = number(project_line(&mut points), -1);
            write!(out,"<p><strong>CVD {}</strong> 股</p><svg viewBox='0 0 600 120' role='img' aria-label='累计成交量差走势' class='flow-chart'><line x1='10' x2='590' y1='{zero}' y2='{zero}' stroke='currentColor' opacity='.35'></line><polyline points='",number(self.cvd,-2)).unwrap();
            for (i, p) in points.chunks_exact(2).enumerate() {
                if i > 0 {
                    out.push(' ')
                }
                write!(out, "{},{}", number(p[0], -1), number(p[1], -1)).unwrap();
            }
            out.push_str("' fill='none' stroke='#3da5ee' stroke-width='2'></polyline>");
            if points.len() == 2 {
                write!(
                    out,
                    "<circle cx='{}' cy='{}' r='4' fill='#3da5ee'></circle>",
                    number(points[0], -1),
                    number(points[1], -1)
                )
                .unwrap();
            }
            out.push_str("</svg>");
        }
        out
    }
}

fn footprint(out: &mut String, bar: &Bar) {
    let levels = bar.levels.as_flattened();
    let mut order = vec![];
    rank_levels(levels, &mut order);
    let poc = order.pop().unwrap();
    write!(out,"<p>Delta {} 股 · POC {}</p><div class='market-flow-scroll'><table class='market-table flow-levels'><thead><tr><th>价位</th><th>买量</th><th>卖量</th><th>未分类</th><th>Delta</th></tr></thead><tbody>",number(bar.delta,-2),number(bar.levels[poc as usize][0],-3)).unwrap();
    for i in order {
        let [price, buy, sell, neutral] = bar.levels[i as usize];
        let class = if i == poc { " class='flow-poc'" } else { "" };
        write!(
            out,
            "<tr{class}><th scope='row'>{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            number(price, -3),
            number(buy, -2),
            number(sell, -2),
            number(neutral, -2),
            number(buy - sell, -2)
        )
        .unwrap();
    }
    out.push_str("</tbody></table></div>");
}

#[no_mangle]
pub extern "C" fn flow_card_input(n: usize) -> *mut u8 {
    CARD.with_borrow_mut(|s| {
        s.input.resize(n, 0);
        s.input.as_mut_ptr()
    })
}
// A hidden page cancels the in-flight ticket without dropping the last
// snapshot. An old response cannot clear an error or restart a second poller.
#[no_mangle]
pub extern "C" fn flow_card_begin(hidden: bool) -> u32 {
    CARD.with_borrow_mut(|s| {
        s.pending = !hidden;
        if hidden {
            return 0;
        }
        s.ticket = s.ticket.wrapping_add(1).max(1);
        s.ticket
    })
}

#[no_mangle]
pub extern "C" fn flow_card_timeout() -> u32 {
    10000
}

#[no_mangle]
pub extern "C" fn flow_card_reply(ticket: u32, ok: bool, timeout: bool) -> u32 {
    CARD.with_borrow_mut(|s| {
        if !s.pending || ticket != s.ticket {
            return 0;
        }
        s.pending = false;
        if timeout {
            s.error = "逐笔行情读取超时".into()
        } else if ok {
            let payload: Value = serde_json::from_slice(&s.input).unwrap_or_default();
            if let Some(ticks) = payload["ticks"].as_array() {
                s.update(ticks);
                s.error.clear();
            } else {
                s.error = "逐笔行情数据不完整".into()
            }
        } else if s.input.is_empty() {
            s.error = "逐笔行情读取失败".into()
        } else {
            s.error = String::from_utf8_lossy(&s.input).into_owned()
        }
        1000
    })
}
#[no_mangle]
pub extern "C" fn flow_card_select() {
    CARD.with_borrow_mut(|s| s.selected = String::from_utf8_lossy(&s.input).into_owned());
}
#[no_mangle]
pub extern "C" fn flow_card_tab(footprint: bool) {
    CARD.with_borrow_mut(|s| s.footprint = footprint);
}
#[no_mangle]
pub extern "C" fn flow_card_render(shell: bool) -> *const u8 {
    CARD.with_borrow_mut(|s|{
        s.html=if shell{
            format!("<h3>订单流</h3><div class='flow-tabs' role='group' aria-label='订单流视图'><button aria-pressed='{}'>累计成交量差 CVD</button><button aria-pressed='{}'>成交量足迹</button></div>",!s.footprint,s.footprint)
        }else{s.body()};
        s.html.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn flow_card_size() -> usize {
    CARD.with_borrow(|s| s.html.len())
}
