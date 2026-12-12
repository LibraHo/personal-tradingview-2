//! Fibonacci retracement display, request ownership and trading-plan actions.
use crate::limit_board::escape;
use serde::Deserialize;
use std::{cell::RefCell, fmt::Write};

#[derive(Deserialize)]
struct Level {
    ratio: f64,
    price: f64,
    ratio_text: String,
    price_text: String,
}
#[derive(Deserialize)]
struct Point {
    price: f64,
    time: String,
    price_text: String,
}
#[derive(Deserialize)]
struct Wave {
    points: [Point; 2],
    levels: Vec<Level>,
    extensions: Vec<Level>,
    extend: bool,
}
#[derive(Default, Deserialize)]
struct ResultData {
    wave: Option<Wave>,
    #[serde(default)]
    stale: bool,
    error: Option<String>,
}
#[derive(Default)]
struct Panel {
    key: String,
    loaded: Option<String>,
    request: u32,
    data: ResultData,
    period: String,
    us: bool,
    has_symbol: bool,
    extension_mode: u8,
    input: Vec<u8>,
    output: String,
}

impl Panel {
    fn levels(&self, include_extensions: bool) -> impl Iterator<Item = &Level> {
        self.data.wave.iter().flat_map(move |wave| {
            let extend = include_extensions
                && (self.extension_mode == 1 || self.extension_mode == 0 && wave.extend);
            wave.levels
                .iter()
                .chain(wave.extensions.iter().filter(move |_| extend))
        })
    }
    fn rows(&self, actions: bool, extensions: bool) -> String {
        let Some(wave) = &self.data.wave else {
            return String::new();
        };
        let [start, end] = &wave.points;
        let anchor = |p: &Point| format!("{} · {}", escape(&p.time), escape(&p.price_text));
        let mut html = format!(
            r#"<p class="plan-help">{} · {}波段 · {}<br>起点 {}<br>终点 {}</p>"#,
            escape(&self.period),
            if end.price > start.price {
                "上行"
            } else {
                "下行"
            },
            if self.us {
                "美东时间"
            } else {
                "北京时间"
            },
            anchor(start),
            anchor(end)
        );
        for (index, level) in self.levels(extensions).enumerate() {
            let kind = if level.ratio > 1. {
                "（扩展）"
            } else if level.ratio == 0. {
                "（终点）"
            } else if level.ratio == 1. {
                "（起点）"
            } else {
                ""
            };
            let _ = write!(
                html,
                r#"<div class="plan-reference-row" data-ratio="{}"><div><span>{}{kind}</span> <strong>{}</strong></div>"#,
                level.ratio,
                escape(&level.ratio_text),
                escape(&level.price_text)
            );
            if actions {
                let _ = write!(
                    html,
                    r#"<button type="button" data-defense="{index}">设为防守</button><button type="button" data-target="{index}">设为止盈</button>"#
                );
            }
            html.push_str("</div>");
        }
        html
    }
    fn panel(&self) -> String {
        if !self.has_symbol {
            return "<p>请先选择标的。</p>".into();
        }
        if self.loaded.as_ref() != Some(&self.key) {
            return r#"<p role="status">正在读取波段…</p>"#.into();
        }
        if let Some(error) = self.data.error.as_ref().filter(|e| !e.is_empty()) {
            return format!(r#"<p role="alert">{}</p>"#, escape(error));
        }
        let mut html = String::new();
        if self.data.stale {
            html.push_str("<p>使用缓存行情</p>");
        }
        if self.data.wave.is_none() {
            html.push_str("<p>当前周期还没有确认一段完整波段。</p>");
            return html;
        }
        html.push_str("<label>顺势扩展<select>");
        for (i, (key, name)) in [
            ("auto", "收盘突破时显示"),
            ("always", "显示"),
            ("off", "隐藏"),
        ]
        .iter()
        .enumerate()
        {
            let selected = if i == usize::from(self.extension_mode) {
                " selected"
            } else {
                ""
            };
            let _ = write!(html, r#"<option value="{key}"{selected}>{name}</option>"#);
        }
        html.push_str("</select></label>");
        html.push_str(&self.rows(true, true));
        html
    }
}
thread_local! { static PANEL: RefCell<Panel> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn fibonacci_input(size: usize) -> *mut u8 {
    PANEL.with_borrow_mut(|s| {
        s.input.resize(size, 0);
        s.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn fibonacci_begin(open: bool, has_symbol: bool, us: bool) -> u32 {
    PANEL.with_borrow_mut(|s| {
        let Ok((key, period)) = serde_json::from_slice::<(String, String)>(&s.input) else {
            return 0;
        };
        s.key = key;
        s.period = period;
        s.has_symbol = has_symbol;
        s.us = us;
        s.request = s.request.wrapping_add(1).max(1);
        if open && has_symbol {
            s.request
        } else {
            0
        }
    })
}
#[no_mangle]
pub extern "C" fn fibonacci_result(request: u32) -> bool {
    PANEL.with_borrow_mut(|s| {
        if s.request != request {
            return false;
        }
        let Ok(data) = serde_json::from_slice::<ResultData>(&s.input) else {
            return false;
        };
        s.data = data;
        s.loaded = Some(s.key.clone());
        true
    })
}
#[no_mangle]
pub extern "C" fn fibonacci_mode(mode: u8) {
    PANEL.with_borrow_mut(|s| s.extension_mode = mode);
}
#[no_mangle]
pub extern "C" fn fibonacci_html(panel: bool, actions: bool) -> *const u8 {
    PANEL.with_borrow_mut(|s| {
        s.output = if panel {
            s.panel()
        } else {
            s.rows(actions, false)
        };
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn fibonacci_action(index: usize, extensions: bool) -> *const u8 {
    PANEL.with_borrow_mut(|s| {
        let value = s.levels(extensions).nth(index).map(|l| {
            (
                l.price,
                format!(
                    "{} · {} {}",
                    s.period,
                    if l.ratio > 1. {
                        "顺势扩展"
                    } else {
                        "斐波那契"
                    },
                    l.ratio_text
                ),
            )
        });
        s.output = serde_json::to_string(&value).unwrap();
        s.output.as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn fibonacci_len() -> usize {
    PANEL.with_borrow(|s| s.output.len())
}
