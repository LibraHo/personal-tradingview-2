//! Plan tracking views have independent daily and candle cursors. Only a
//! response to the current request may append records or advance a cursor.
use crate::{
    analytics_view::{number, text},
    scan_history::truth,
    scan_panel::{items, string},
};
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::{cell::RefCell, fmt::Write};

fn hit(value: &Value, price: &Value, partial: bool) -> &'static str {
    match value.as_bool() {
        Some(true) => "已触及",
        Some(false) => "未触及",
        None if partial || !price.is_null() => "待确认",
        None => "无点位",
    }
}

pub(super) fn price(value: &Value) -> String {
    let Some(n) = value.as_f64() else {
        return "—".into();
    };
    let magnitude = n.abs();
    let digits = if magnitude > 0. && magnitude < 0.0001 {
        (-magnitude.log10().floor() + 1.).min(8.) as i32
    } else {
        4
    };
    let formatted = number(n, digits);
    let s = formatted.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

fn day_row(r: &Value) -> String {
    let partial = r["full_session"] != true;
    let count = truth(&r["incomplete_count"]);
    let hit = |key: &str, level: &str| hit(&r[key], &r[level], partial || count);
    let mut detail = format!("版本 {}", text(&r["revision"]));
    if partial {
        detail.push_str(" · 盘中生效");
    }
    if count {
        write!(detail, " · {} 根待确认", text(&r["incomplete_count"])).unwrap();
    }
    let change = if r["change"].as_f64().is_some_and(|n| n > 0.) {
        "+"
    } else {
        ""
    };
    format!("<tr><td>{}<small>{detail}</small></td><td>{}</td><td>{}</td><td>{change}{}</td><td>{}</td><td>{} / {}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
        text(&r["day"]),price(&r["open_stop"]),price(&r["close_stop"]),price(&r["change"]),price(&r["take_profit"]),
        price(&r["low"]),price(&r["high"]),price(&r["close"]),hit("stop_hit","open_stop"),hit("profit_hit","take_profit"))
}
fn bar_row(r: &Value, periods: &Value) -> String {
    let error = truth(&r["error"]);
    let partial = r["full_session"] != true || error;
    let mut status = if error {
        text(&r["error"])
    } else {
        "已记录".into()
    };
    if truth(&r["next_retry"]) {
        write!(status, "<small>下次重试 {}</small>", text(&r["retryTime"])).unwrap();
    }
    format!(
        "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} / {}</td><td>{status}</td></tr>",
        text(&r["closeTime"]),
        text(&periods[string(&r["period"])]),
        price(&r["open_stop"]),
        price(&r["close_stop"]),
        hit(&r["stop_hit"], &r["open_stop"], partial),
        hit(&r["profit_hit"], &r["take_profit"], partial)
    )
}

#[derive(Default)]
struct Page {
    token: Option<u32>,
    before: String,
    next: String,
    error: String,
    status: String,
    rows: IndexMap<String, String>,
}
impl Page {
    fn render(&self, out: &mut String, bars: bool) {
        let kind = if bars { "bars" } else { "days" };
        let loading = self.token.is_some();
        let retry = |html: &mut String| {
            if !self.error.is_empty() {
                write!(
                    html,
                    r#"<p role="alert">{} <button data-event="retry-{kind}">重试</button></p>"#,
                    self.error
                )
                .unwrap();
            }
        };
        if !bars {
            retry(out);
            if !self.status.is_empty() {
                write!(out, r#"<p role="status">{}</p>"#, self.status).unwrap();
            }
        }
        if !self.rows.is_empty() {
            let headings: &[&str] = if bars {
                &[
                    "收盘时间",
                    "周期",
                    "本根防守",
                    "收盘防守",
                    "止损 / 止盈",
                    "状态",
                ]
            } else {
                &[
                    "交易日",
                    "盘初防守",
                    "收盘防守",
                    "点位变化",
                    "止盈位",
                    "最低 / 最高",
                    "收盘价",
                    "止损",
                    "止盈",
                ]
            };
            write!(
                out,
                r#"<div class="book-table"><table class="market-table plan-{kind}"><thead><tr>"#
            )
            .unwrap();
            for h in headings {
                write!(out, "<th>{h}</th>").unwrap();
            }
            out.push_str("</tr></thead><tbody>");
            for row in self.rows.values() {
                out.push_str(row);
            }
            out.push_str("</tbody></table></div>");
        }
        if loading {
            out.push_str(if bars {
                "<p>读取中…</p>"
            } else {
                r#"<p role="status">读取跟踪记录…</p>"#
            });
        }
        if bars {
            retry(out);
        }
        if !loading && self.error.is_empty() && self.rows.is_empty() {
            out.push_str(if bars {
                "<p>暂无已收盘的跟踪记录。</p>"
            } else {
                "<p>暂无每日汇总。</p>"
            });
        }
        if !self.next.is_empty() {
            write!(
                out,
                r#"<button data-event="next-{kind}"{}>{}</button>"#,
                if loading { " disabled" } else { "" },
                if bars {
                    "更早的 K 线"
                } else {
                    "更早记录"
                }
            )
            .unwrap();
        }
    }
}

#[derive(Default)]
struct History {
    id: String,
    periods: Value,
    period: String,
    expanded: bool,
    serial: u32,
    days: Page,
    bars: Page,
}
impl History {
    fn render(&self) -> String {
        let note = if self.period.is_empty() {
            "后台跟踪已关闭，历史记录仍可查看。".into()
        } else {
            format!(
                "按{}收盘记录。每根使用当时已生效的防守位判断触及。",
                text(&self.periods[&self.period])
            )
        };
        let mut out = format!(
            r#"<h3>每日点位跟踪</h3><p class="review-muted">{note}</p><button data-event="toggle" aria-expanded="{}">查看 K 线明细</button>"#,
            self.expanded
        );
        if self.expanded {
            out.push_str("<section><h4>K 线收盘记录</h4>");
            self.bars.render(&mut out, true);
            out.push_str("</section>");
        }
        self.days.render(&mut out, false);
        out
    }
    fn event(&mut self, d: &Value) -> Value {
        let action = string(&d["event"]);
        match action {
            "open" => {
                *self = Self {
                    id: string(&d["id"]).into(),
                    periods: d["periods"].clone(),
                    period: string(&d["period"]).into(),
                    serial: self.serial,
                    ..Self::default()
                };
            }
            "toggle" => {
                self.expanded = !self.expanded;
                self.bars = Page::default();
                if !self.expanded {
                    return json!({"html":self.render(),"cancel":"bars"});
                }
            }
            "reply" => {
                let bars = d["source"] == "bars";
                let page = if bars { &mut self.bars } else { &mut self.days };
                if !page.token.is_some_and(|t| d["token"] == t) {
                    return Value::Null;
                }
                page.token = None;
                if !d["error"].is_null() {
                    page.error = text(&d["error"]);
                } else {
                    let data = &d["data"];
                    if page.before.is_empty() {
                        page.rows.clear();
                    }
                    for r in items(&data["items"]) {
                        if bars {
                            page.rows
                                .insert(page.rows.len().to_string(), bar_row(r, &self.periods));
                        } else {
                            page.rows.insert(string(&r["day"]).into(), day_row(r));
                        }
                    }
                    page.status = text(&data["status"]["error"]);
                    let cursor = &data["next_before"];
                    page.next = if truth(cursor) {
                        crate::scan_history::text(cursor)
                    } else {
                        String::new()
                    };
                }
                return json!({"html":self.render()});
            }
            "retry-days" | "next-days" | "retry-bars" | "next-bars" => {}
            _ => return Value::Null,
        }
        let bars = action == "toggle" || action.ends_with("-bars");
        if bars && !self.expanded {
            return Value::Null;
        }
        let page = if bars { &mut self.bars } else { &mut self.days };
        if page.token.is_some() {
            return Value::Null;
        }
        if action.starts_with("next-") {
            if page.next.is_empty() {
                return Value::Null;
            }
            page.before.clone_from(&page.next);
        }
        self.serial = self.serial.wrapping_add(1).max(1);
        page.token = Some(self.serial);
        page.error.clear();
        let source = if bars { "bars" } else { "daily" };
        let mut path = format!("plans/{}/{source}?limit=30", self.id);
        if !page.before.is_empty() {
            write!(path, "&before={}", page.before).unwrap();
        }
        json!({"html":self.render(),"request":{"source":source,"path":path,"token":self.serial}})
    }
}

thread_local! { static HISTORY:RefCell<History>=RefCell::default(); }
pub(super) fn dispatch(d: &Value) -> Value {
    HISTORY.with_borrow_mut(|h| h.event(d))
}
